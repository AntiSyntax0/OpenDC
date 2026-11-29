//! Outages of the utility lines. The lines of one provider fail together, so a
//! second provider is worth more than a second line from the first.

use std::collections::{BTreeMap, BTreeSet};

use opendc_data::defs::Service;
use opendc_data::{Id, Registry};
use serde::{Deserialize, Serialize};

use crate::campus::Campus;
use crate::{Rng, TICKS_PER_DAY};

/// A new company is left in peace for this long,
pub const NEW_QUIET_DAYS: u64 = 30;
/// and one from before there were outages for this long.
pub const OLD_SAVE_QUIET_DAYS: u64 = 60;
const YEAR_MINUTES: u64 = 365 * TICKS_PER_DAY as u64;
/// An outage this long is felt far and wide, and slows fuel deliveries.
const WIDE_MINUTES: u64 = 4 * 60;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Fate {
    provider: Id,
    service: Service,
    /// When the next outage begins.
    next: u64,
    /// When the one under way ends, and when it began. Zero for neither.
    until: u64,
    since: u64,
}

/// Something that happened to a provider's lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GridNews {
    pub provider: Id,
    pub service: Service,
    pub down: bool,
    /// Whether it is one cut line and not the provider's whole network.
    pub cut: bool,
}

/// A line that a digger has cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cut {
    pub hookup: u32,
    pub from: u64,
    pub until: u64,
    /// Whether it has happened yet.
    pub told: bool,
}

/// The chance, out of this, that a line in service is cut on a given day.
const DIG_OF: u32 = 100_000;
const DIG_CHANCE: u32 = 8;
/// The least time it takes to dig a cut line up and join it, and the most
/// that can come on top.
const SPLICE_MINUTES: u64 = 4 * 60;
const SPLICE_SPREAD: u32 = 16 * 60;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grid {
    rng: Rng,
    /// Nothing fails before this.
    quiet_until: u64,
    /// How often things fail, in percent of usual. Zero for never.
    outage_percent: u16,
    fates: Vec<Fate>,
    /// An older company has yet to be told that lines can now fail.
    warn: bool,
    #[serde(default)]
    cuts: Vec<Cut>,
}

impl Default for Grid {
    fn default() -> Self {
        Self::new(0, 100, 0)
    }
}

/// Outages in ten years of a line that promises some uptime, given in
/// hundredths of a percent.
pub fn outages_per_decade(uptime_bps: u16) -> u64 {
    let short = u64::from(10_000_u16.saturating_sub(uptime_bps));
    10 + short.min(20) * 2 + short.saturating_sub(20) / 4
}

/// How long an outage lasts, in minutes. Most are over almost at once.
fn duration(rng: &mut Rng) -> u64 {
    let within = |rng: &mut Rng, low: u32, high: u32| u64::from(low + rng.below(high - low + 1));
    match rng.below(1000) {
        0..500 => 1,
        500..800 => within(rng, 2, 30),
        800..950 => within(rng, 31, 4 * 60),
        950..995 => within(rng, 4 * 60 + 1, 12 * 60),
        _ => within(rng, 24 * 60, 72 * 60),
    }
}

impl Grid {
    pub(crate) fn new(seed: u64, outage_percent: u16, quiet_until: u64) -> Self {
        Self {
            // A stream of its own, so that outages shift nothing else.
            rng: Rng::new(seed, 2),
            quiet_until,
            outage_percent,
            fates: Vec::new(),
            warn: false,
            cuts: Vec::new(),
        }
    }

    pub fn quiet_until(&self) -> u64 {
        self.quiet_until
    }

    pub fn outage_percent(&self) -> u16 {
        self.outage_percent
    }

    /// Starts leaving the lines in peace, for a game from before outages.
    pub(crate) fn for_old_save(seed: u64, outage_percent: u16, now: u64) -> Self {
        let quiet = now + OLD_SAVE_QUIET_DAYS * u64::from(TICKS_PER_DAY);
        Self {
            warn: outage_percent > 0,
            ..Self::new(seed, outage_percent, quiet)
        }
    }

    /// Whether the warning is due, which it is once.
    pub(crate) fn take_warning(&mut self) -> bool {
        std::mem::take(&mut self.warn)
    }

    /// Whether an outage that has gone on a long time is under way.
    pub fn wide_outage(&self, now: u64) -> bool {
        self.fates.iter().any(|f| {
            f.service == Service::Power
                && f.until > 0
                && now.saturating_sub(f.since) >= WIDE_MINUTES
        })
    }

    /// A number below `bound`, from the supplies' own stream of luck.
    pub(crate) fn roll(&mut self, bound: u32) -> u32 {
        self.rng.below(bound)
    }

    /// Brings an outage about at once, for tests.
    #[doc(hidden)]
    pub fn fail_now(&mut self, provider: &Id, service: Service, now: u64, minutes: u64) {
        self.fates
            .retain(|f| f.provider != *provider || f.service != service);
        self.fates.push(Fate {
            provider: provider.clone(),
            service,
            next: now,
            until: now + minutes,
            since: now,
        });
    }

    /// How often things fail today, in percent of usual: not at all while a
    /// company is still being left in peace.
    pub fn wear_percent(&self, now: u64) -> u32 {
        if now < self.quiet_until {
            0
        } else {
            u32::from(self.outage_percent)
        }
    }

    /// Settles which lines a digger will cut in the day now starting.
    pub(crate) fn dig(&mut self, campus: &Campus, now: u64) {
        let chance = DIG_CHANCE * self.wear_percent(now) / 100;
        if chance == 0 {
            return;
        }
        for (number, hookup) in campus.hookups() {
            if hookup.active.is_none() || self.cuts.iter().any(|c| c.hookup == number) {
                continue;
            }
            if self.rng.below(DIG_OF) < chance {
                let from = now + u64::from(self.rng.below(TICKS_PER_DAY));
                let until = from + SPLICE_MINUTES + u64::from(self.rng.below(SPLICE_SPREAD));
                self.cuts.push(Cut {
                    hookup: number,
                    from,
                    until,
                    told: false,
                });
            }
        }
    }

    /// Cuts a line at once, for tests.
    #[doc(hidden)]
    pub fn cut_now(&mut self, hookup: u32, now: u64, minutes: u64) {
        self.cuts.retain(|c| c.hookup != hookup);
        self.cuts.push(Cut {
            hookup,
            from: now,
            until: now + minutes,
            told: false,
        });
    }

    /// Whether a line is cut at the moment.
    pub fn is_cut(&self, hookup: u32) -> bool {
        self.cuts.iter().any(|c| c.hookup == hookup && c.told)
    }

    /// The time from `from` to the next outage.
    fn gap(&mut self, from: u64, uptime_bps: u16) -> u64 {
        let rate = outages_per_decade(uptime_bps) * u64::from(self.outage_percent);
        if rate == 0 {
            return u64::MAX;
        }
        let mean = YEAR_MINUTES * 10 * 100 / rate;
        let spread = u32::try_from(mean * 3 / 2).unwrap_or(u32::MAX).max(1);
        from.saturating_add(mean / 4 + u64::from(self.rng.below(spread)))
    }

    /// One minute: starts and ends outages, and marks the lines that are out.
    pub(crate) fn step(
        &mut self,
        registry: &Registry,
        campus: &mut Campus,
        now: u64,
    ) -> Vec<GridNews> {
        // Each provider's worst promise among the lines in service.
        let mut served: BTreeMap<(Id, Service), (u16, Vec<u32>)> = BTreeMap::new();
        for (number, hookup) in campus.hookups() {
            let Some(active) = &hookup.active else {
                continue;
            };
            let Some(plan) = registry.utility_plan.get(&active.plan) else {
                continue;
            };
            let key = (plan.spec.provider.clone(), active.service);
            let entry = served.entry(key).or_insert((u16::MAX, Vec::new()));
            entry.0 = entry.0.min(plan.spec.uptime_bps);
            entry.1.push(number);
        }
        self.fates
            .retain(|f| served.contains_key(&(f.provider.clone(), f.service)));
        let mut news = Vec::new();
        let mut down = BTreeSet::new();
        for ((provider, service), (uptime, lines)) in served {
            let known = self
                .fates
                .iter()
                .position(|f| f.provider == provider && f.service == service);
            let at = match known {
                Some(at) => at,
                None => {
                    let next = self.gap(now.max(self.quiet_until), uptime);
                    self.fates.push(Fate {
                        provider: provider.clone(),
                        service,
                        next,
                        until: 0,
                        since: 0,
                    });
                    self.fates.len() - 1
                }
            };
            let fate = &self.fates[at];
            let tell = |down| GridNews {
                provider: provider.clone(),
                service,
                down,
                cut: false,
            };
            if fate.until > 0 && now >= fate.until {
                let next = self.gap(now.max(self.quiet_until), uptime);
                let fate = &mut self.fates[at];
                (fate.until, fate.next) = (0, next);
                news.push(tell(false));
            } else if fate.until == 0 && now >= fate.next && now >= self.quiet_until {
                let lasts = duration(&mut self.rng);
                let fate = &mut self.fates[at];
                (fate.since, fate.until) = (now, now + lasts);
                news.push(tell(true));
            }
            if self.fates[at].until > 0 {
                down.extend(lines);
            }
        }
        // Diggers.
        self.cuts.retain_mut(|cut| {
            let line = campus.hookup(cut.hookup);
            let Some(active) = line.and_then(|h| h.active.as_ref()) else {
                return false;
            };
            let plan = registry.utility_plan.get(&active.plan);
            let tell = |down, cut| {
                plan.map(|p| GridNews {
                    provider: p.spec.provider.clone(),
                    service: active.service,
                    down,
                    cut,
                })
            };
            if now >= cut.until {
                if cut.told {
                    news.extend(tell(false, false));
                }
                return false;
            }
            if now >= cut.from {
                if !std::mem::replace(&mut cut.told, true) {
                    news.extend(tell(true, true));
                }
                down.insert(cut.hookup);
            }
            true
        });
        campus.set_down(down);
        news
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_poorer_promise_means_more_outages() {
        assert_eq!(outages_per_decade(9999), 12);
        assert_eq!(outages_per_decade(9995), 20);
        assert_eq!(outages_per_decade(9980), 50);
        assert_eq!(outages_per_decade(9900), 70);
    }

    #[test]
    fn most_outages_are_short_and_none_is_endless() {
        let mut rng = Rng::new(7, 2);
        let all: Vec<u64> = (0..10_000).map(|_| duration(&mut rng)).collect();
        let short = all.iter().filter(|&&m| m <= 30).count();
        assert!((7_500..8_500).contains(&short), "{short}");
        assert!(all.iter().all(|&m| (1..=72 * 60).contains(&m)));
    }
}
