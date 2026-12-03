//! Rival companies: what they offer, what happens to them, the clients they
//! take, and the offers that bring clients back.

use std::collections::BTreeMap;

use opendc_data::{Id, Registry};
use serde::{Deserialize, Serialize};

use super::clients::{Leaving, Signing};
use super::security::dice;
use super::{Business, Event, Ground, PlanTerms, Promo};
use crate::CommandError as E;
use opendc_data::defs::Sizing;

/// Days a lost client can be won back.
pub const WIN_BACK_DAYS: u8 = 14;
/// The most that can be taken off, in percent, and for how many months.
pub const MOST_DISCOUNT: u8 = 30;
const DISCOUNT_MONTHS: u8 = 3;
/// How many lost clients are kept.
const KEPT: usize = 12;
/// Chance in a thousand each day of a price cut, and of a launch.
const CUT_MILLI: u32 = 20;
const LAUNCH_MILLI: u32 = 10;
const CUT_DAYS: u8 = 10;
const CUT_POINTS: u16 = 15;
const OUTAGE_DAYS: u8 = 3;
const LAUNCH_DAYS: u8 = 7;
/// Shoppers a launch takes, and an outage sends, in percent.
const LAUNCH_TAKES: u64 = 15;
const OUTAGE_SENDS: u64 = 10;
/// The most a rival can add to the chance of not renewing.
const MOST_PULL: i64 = 30;

/// What a rival is doing now. Each count is days left.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RivalNow {
    pub cut_days: u8,
    pub down_days: u8,
    pub launch_days: u8,
}

/// A client who left, and may come back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Departed {
    pub number: u32,
    pub name: String,
    pub why: Leaving,
    /// The rival they went to, if one took them.
    pub rival: Option<Id>,
    pub days_left: u8,
    pub(super) segment: Id,
    pub(super) plan: u32,
    pub(super) terms: PlanTerms,
    pub(super) need: Sizing,
    pub(super) addons: Vec<Id>,
    pub(super) months: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Rivals {
    now: BTreeMap<Id, RivalNow>,
    gone: Vec<Departed>,
    /// Clients who have decided to go to a rival, until they leave.
    pub(super) taken: BTreeMap<u32, Id>,
}

/// A rival as clients up for renewal weigh it.
pub(super) struct Competitor {
    id: Id,
    price: i64,
    quality: i64,
    segments: Vec<Id>,
}

/// The chance in percent, added to a client's chance of not renewing, that a
/// rival draws them away, and the rival.
pub(super) fn pull(
    rivals: &[Competitor],
    segment: &Id,
    satisfaction: u16,
    strikes: i64,
) -> Option<(i64, Id)> {
    let mut best: Option<(i64, Id)> = None;
    for rival in rivals.iter().filter(|r| r.segments.contains(segment)) {
        let cheaper = (strikes - rival.price).max(0) / 2;
        let better = (rival.quality - i64::from(satisfaction)).max(0) / 20;
        let pull = (cheaper + better).min(MOST_PULL);
        if pull > 0 && best.as_ref().is_none_or(|(p, _)| pull > *p) {
            best = Some((pull, rival.id.clone()));
        }
    }
    best
}

impl Business {
    /// What a rival is doing, if it competes yet.
    pub fn rival_now(&self, registry: &Registry, id: &Id) -> Option<RivalNow> {
        let entry = registry.rival.get(id)?;
        (self.unlock_reputation() >= entry.spec.min_reputation)
            .then(|| self.rivals.now.get(id).copied().unwrap_or_default())
    }

    /// The rivals that compete, with what they are doing.
    pub fn rivals<'a>(
        &'a self,
        registry: &'a Registry,
    ) -> impl Iterator<Item = (&'a Id, RivalNow)> + 'a {
        registry
            .rival
            .keys()
            .filter_map(|id| self.rival_now(registry, id).map(|now| (id, now)))
    }

    /// A rival's price now, as a percent of the going rate.
    pub fn rival_price(registry: &Registry, id: &Id, now: RivalNow) -> i64 {
        let base = registry
            .rival
            .get(id)
            .map_or(100, |r| i64::from(r.spec.price_percent));
        if now.cut_days > 0 {
            base - i64::from(CUT_POINTS)
        } else {
            base
        }
    }

    /// Lost clients who may be won back.
    pub fn departed(&self) -> &[Departed] {
        &self.rivals.gone
    }

    /// How many more or fewer shoppers rivals bring, in percent of usual.
    pub(super) fn rival_leads(&self, registry: &Registry) -> u64 {
        let mut percent: u64 = 100;
        for (_, now) in self.rivals(registry) {
            if now.launch_days > 0 {
                percent = percent.saturating_sub(LAUNCH_TAKES);
            }
            if now.down_days > 0 {
                percent += OUTAGE_SENDS;
            }
        }
        percent
    }

    /// The rivals that are drawing clients away today.
    pub(super) fn competitors(&self, registry: &Registry) -> Vec<Competitor> {
        self.rivals(registry)
            .filter(|(_, now)| now.down_days == 0)
            .filter_map(|(id, now)| {
                let rival = registry.rival.get(id)?;
                Some(Competitor {
                    id: id.clone(),
                    price: Self::rival_price(registry, id, now),
                    quality: i64::from(rival.spec.quality),
                    segments: rival.spec.segments.clone(),
                })
            })
            .collect()
    }

    /// Notes that a client left, and may be won back.
    pub(super) fn note_departed(&mut self, number: u32, why: Leaving, client: &super::Client) {
        if !matches!(why, Leaving::Cancelled | Leaving::Unhappy | Leaving::Rival) {
            return;
        }
        let rival = self.rivals.taken.remove(&number);
        if self.rivals.gone.len() == KEPT {
            self.rivals.gone.remove(0);
        }
        self.rivals.gone.push(Departed {
            number,
            name: client.name.clone(),
            why,
            rival,
            days_left: WIN_BACK_DAYS,
            segment: client.segment.clone(),
            plan: client.plan,
            terms: client.terms.clone(),
            need: client.need,
            addons: client.addons.clone(),
            months: client.months,
        });
    }

    /// The chance in percent that an offer brings a lost client back.
    pub fn win_back_chance(&self, registry: &Registry, lost: &Departed, discount: u8) -> u32 {
        let base: i64 = match lost.why {
            Leaving::Rival => 25,
            Leaving::Cancelled => 40,
            _ => 10,
        };
        let rival_cheap = lost
            .rival
            .as_ref()
            .and_then(|id| self.rival_now(registry, id).map(|now| (id, now)))
            .is_some_and(|(id, now)| now.cut_days > 0 && registry.rival.contains_key(id));
        let name = (self.reputation().min(super::LEVEL_POINTS) / 50) as i64;
        let chance = base + i64::from(discount) * 2 + name - if rival_cheap { 10 } else { 0 };
        chance.clamp(0, 90) as u32
    }

    /// Makes an offer to a lost client.
    pub(crate) fn win_back(
        &mut self,
        ground: &mut Ground<'_>,
        number: u32,
        discount: u8,
    ) -> Result<(), E> {
        if discount > MOST_DISCOUNT {
            return Err(E::NothingToDo);
        }
        let at = self
            .rivals
            .gone
            .iter()
            .position(|d| d.number == number)
            .ok_or(E::UnknownClient)?;
        let lost = self.rivals.gone[at].clone();
        let chance = self.win_back_chance(ground.registry, &lost, discount);
        if ground.rng.below(100) >= chance {
            self.rivals.gone.remove(at);
            self.tell(
                ground.date,
                &lost.name,
                &lost.terms.name,
                Event::WinBackRefused,
            );
            return Ok(());
        }
        let mut terms = lost.terms.clone();
        if discount > 0 {
            terms.promo = Some(Promo {
                percent: discount,
                months: DISCOUNT_MONTHS,
                days_left: u16::from(DISCOUNT_MONTHS) * 30,
            });
        }
        let signing = Signing {
            segment: lost.segment,
            plan: lost.plan,
            terms,
            need: lost.need,
            addons: lost.addons,
            months: lost.months,
        };
        if !self.sign(ground, signing) {
            return Err(E::NoRoom);
        }
        self.rivals.gone.remove(at);
        self.tell(ground.date, &lost.name, &lost.terms.name, Event::WonBack);
        Ok(())
    }

    /// A day among the rivals: what befalls them, and the lost clients' wait.
    pub(super) fn rivals_day(&mut self, ground: &mut Ground<'_>) {
        let registry = ground.registry;
        self.rivals.gone.retain_mut(|d| {
            d.days_left = d.days_left.saturating_sub(1);
            d.days_left > 0
        });
        let ids: Vec<Id> = registry.rival.keys().cloned().collect();
        for (at, id) in ids.into_iter().enumerate() {
            let salt = 0x71_0000 + 8 * at as u64;
            let (seed, today) = (self.security_seed, self.day);
            let dice = |k: u64| dice(seed, today, salt + k, 1000);
            let Some(rival) = registry.rival.get(&id) else {
                continue;
            };
            let name = rival.name.clone();
            let outage = u32::from(rival.spec.outage_milli);
            let competing = self.unlock_reputation() >= rival.spec.min_reputation;
            let mut now = self.rivals.now.get(&id).copied().unwrap_or_default();
            let (cut, down, launch) = (now.cut_days, now.down_days, now.launch_days);
            now.cut_days = cut.saturating_sub(1);
            now.down_days = down.saturating_sub(1);
            now.launch_days = launch.saturating_sub(1);
            if competing {
                if cut == 0 && dice(0) < CUT_MILLI {
                    now.cut_days = CUT_DAYS;
                    let percent = i64::from(CUT_POINTS).to_string();
                    self.tell(ground.date, &name, &percent, Event::RivalCut);
                }
                if down == 0 && outage > 0 && dice(1) < outage {
                    now.down_days = OUTAGE_DAYS;
                    self.tell(ground.date, &name, "", Event::RivalOutage);
                }
                if launch == 0 && dice(2) < LAUNCH_MILLI {
                    now.launch_days = LAUNCH_DAYS;
                    self.tell(ground.date, &name, "", Event::RivalLaunch);
                }
            }
            self.rivals.now.insert(id, now);
        }
    }
}
