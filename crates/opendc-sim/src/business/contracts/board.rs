//! The job board: what is offered, taking it on, and bidding for it.

use opendc_data::defs::{ContractKind, Role};
use opendc_data::{Id, Registry, defs};

use super::{Bid, Contract, ContractState, Job, Offer, Source, Unit, product_of};
use crate::business::{Business, Event, Ground, LEVEL_POINTS, rate_of};
use crate::{CommandError as E, Money};

/// Offers on the board for a company of no name, how much more name brings one
/// more, and the most there are.
const BOARD_BASE: usize = 3;
const REPUTATION_A_SLOT: u32 = 150;
const BOARD_MOST: usize = 8;
/// The hour new jobs are posted.
pub(super) const POSTING_HOUR: u32 = 8;
/// The chance in percent that an empty place on the board is filled that day.
const FILL_PERCENT: u32 = 55;
/// The fewest and most days an offer stays.
const OFFER_DAYS: (u32, u32) = (3, 6);
/// The chance in percent that a new offer is from someone already known.
const KNOWN_PERCENT: u32 = 40;
/// The lowest and highest bid, in percent of the guide price, and the steps
/// between.
pub const BID_RANGE: (u16, u16) = (80, 150);
pub const BID_STEP: u16 = 5;
/// The fewest and most hours before a bid is answered.
const ANSWER_HOURS: (u32, u32) = (8, 30);
const SETUP_MINUTES: u16 = 10;

/// A number from the least to the most.
fn between(rng: &mut crate::Rng, least: u32, most: u32) -> u32 {
    least + rng.below(most.saturating_sub(least) + 1)
}

/// What a job of this shape pays: a month, or for batch work all of it.
fn price(registry: &Registry, spec: &defs::Contract, job: &Job) -> Money {
    if job.kind == ContractKind::Batch {
        let work = i64::try_from(job.work).unwrap_or(i64::MAX);
        let cents = spec.base_cents + work.saturating_mul(spec.work_cents) / 100;
        return Money::from_cents((cents / 100) * 100);
    }
    let product = product_of(spec.role, spec.service.as_ref());
    let unit = rate_of(registry, product, spec.service.as_ref(), &job.size);
    let agreement = job
        .sla
        .as_ref()
        .and_then(|s| registry.sla.get(s))
        .map_or(100, |s| i64::from(s.spec.pay_percent));
    let cents =
        unit.cents() * i64::from(job.units) * i64::from(spec.rate_percent) / 100 * agreement / 100;
    Money::from_cents((cents / 100) * 100)
}

impl Business {
    /// The chance in percent that a bid wins an offer.
    pub fn bid_chance(&self, client: &str, percent: u16) -> u32 {
        let mut chance = 70 - (i64::from(percent) - 100) * 2;
        chance += i64::from(self.reputation().min(LEVEL_POINTS) / 50);
        if let Some(account) = self.account(client) {
            chance += (i64::from(account.regard) - 500) / 25;
        }
        chance.clamp(2, 97) as u32
    }

    /// An hour at the job board: posting new work in the morning, and
    /// answering bids that are due.
    pub(in crate::business) fn run_board(&mut self, ground: &mut Ground<'_>, hour: u32) {
        if !self.jobs.opened {
            self.jobs.opened = true;
            self.fill_board(ground.registry, 100);
        } else if hour == POSTING_HOUR {
            self.fill_board(ground.registry, FILL_PERCENT);
        }
        let due: Vec<u32> = self
            .jobs
            .offers
            .iter()
            .filter(|o| o.bid.is_some_and(|b| b.answers_at <= ground.now))
            .map(|o| o.number)
            .collect();
        for number in due {
            self.answer_bid(ground, number);
        }
    }

    /// Takes away offers whose time is up.
    pub(super) fn expire_offers(&mut self) {
        let day = self.day;
        let contracts = &self.jobs.contracts;
        self.jobs.offers.retain(|o| {
            let gone = match o.source {
                Source::Renewal(of) => !contracts.contains_key(&of),
                _ => false,
            };
            !gone && (o.bid.is_some() || o.expires_day > day)
        });
    }

    fn fill_board(&mut self, registry: &Registry, chance: u32) {
        let reputation = self.reputation();
        let unlocked = self.unlock_reputation();
        let most = (BOARD_BASE + (reputation / REPUTATION_A_SLOT) as usize).min(BOARD_MOST);
        let posted = self
            .jobs
            .offers
            .iter()
            .filter(|o| o.source == Source::Board && o.bid.is_none())
            .count();
        for _ in posted..most {
            if self.jobs.rng.below(100) >= chance {
                continue;
            }
            let Some(template) = self.pick_template(registry, unlocked) else {
                return;
            };
            if let Some(job) = self.draw_job(registry, &template, None) {
                self.post(registry, job, Source::Board);
            }
        }
    }

    fn pick_template(&mut self, registry: &Registry, reputation: u32) -> Option<Id> {
        let open: Vec<(&Id, u32)> = registry
            .contract
            .iter()
            .filter(|(_, c)| c.spec.min_reputation <= reputation)
            .filter(|(_, c)| c.spec.research.as_ref().is_none_or(|r| self.researched(r)))
            .map(|(id, c)| (id, u32::from(c.spec.weight)))
            .collect();
        let total: u32 = open.iter().map(|&(_, w)| w).sum();
        if total == 0 {
            return None;
        }
        let mut pick = self.jobs.rng.below(total);
        open.into_iter().find_map(|(id, weight)| {
            if pick < weight {
                Some(id.clone())
            } else {
                pick -= weight;
                None
            }
        })
    }

    /// Works out the particulars of a new job of one kind, for a client who is
    /// given or drawn.
    pub(super) fn draw_job(
        &mut self,
        registry: &Registry,
        template: &Id,
        client: Option<String>,
    ) -> Option<Job> {
        let spec = &registry.contract.get(template)?.spec;
        let client = match client {
            Some(client) => client,
            None => {
                let known: Vec<&String> = spec
                    .clients
                    .iter()
                    .filter(|n| self.jobs.accounts.contains_key(*n))
                    .collect();
                if !known.is_empty() && self.jobs.rng.below(100) < KNOWN_PERCENT {
                    known[self.jobs.rng.below(known.len() as u32) as usize].clone()
                } else {
                    let at = self.jobs.rng.below(spec.clients.len().max(1) as u32);
                    spec.clients.get(at as usize)?.clone()
                }
            }
        };
        let standing = self.unlock_reputation();
        let rng = &mut self.jobs.rng;
        let mut job = Job {
            template: template.clone(),
            client,
            kind: spec.kind,
            units: 0,
            size: spec.size,
            months: 0,
            sla: None,
            work: 0,
            hours: 0,
            pay: Money::ZERO,
        };
        if spec.kind == ContractKind::Batch {
            // Round figures read better.
            job.work = u64::from(between(rng, spec.work[0], spec.work[1]) / 100 * 100).max(100);
            job.hours = between(rng, spec.hours[0].into(), spec.hours[1].into()) as u16;
        } else {
            job.units = between(rng, spec.units[0].into(), spec.units[1].into()) as u16;
            job.months = *spec
                .months
                .get(rng.below(spec.months.len() as u32) as usize)?;
            // The strictest tiers are offered only to those with a name.
            let open: Vec<&Id> = spec
                .slas
                .iter()
                .filter(|&id| {
                    registry
                        .sla
                        .get(id)
                        .is_some_and(|s| s.spec.min_reputation <= standing)
                })
                .collect();
            job.sla = open
                .get(rng.below(open.len().max(1) as u32) as usize)
                .map(|&id| id.clone());
        }
        let pay = self.market_worth(price(registry, spec, &job));
        job.pay = Money::from_cents((pay.cents() / 100) * 100);
        Some(job)
    }

    /// Posts a job of one kind on request, whatever the company's name.
    /// Returns whether there was one to post.
    pub(crate) fn post_job(&mut self, registry: &Registry, template: &Id) -> bool {
        let Some(job) = self.draw_job(registry, template, None) else {
            return false;
        };
        self.post(registry, job, Source::Board);
        true
    }

    /// Puts a job up as an offer.
    pub(super) fn post(&mut self, registry: &Registry, job: Job, source: Source) {
        let biddable = source == Source::Board
            && registry
                .contract
                .get(&job.template)
                .is_some_and(|t| t.spec.bid);
        let stays = between(&mut self.jobs.rng, OFFER_DAYS.0, OFFER_DAYS.1);
        let number = self.jobs.next_number();
        self.jobs.offers.push(Offer {
            number,
            job,
            source,
            biddable,
            expires_day: self.day + stays,
            bid: None,
        });
    }

    /// Whether a pool can take a job at all, whatever room it has.
    pub fn pool_suits(&self, registry: &Registry, template: &Id, pool: u32) -> Result<(), E> {
        let spec = &registry.contract.get(template).ok_or(E::UnknownItem)?.spec;
        let pool = self.pool(pool).ok_or(E::UnknownPool)?;
        let os = &registry.os.get(&pool.system).ok_or(E::UnknownItem)?.spec;
        if os.role != spec.role {
            return Err(E::WrongPool);
        }
        if spec.supported_os && !os.supported {
            return Err(E::NeedsSupportedSystem);
        }
        Ok(())
    }

    fn check_terms_of_taking(
        &self,
        registry: &Registry,
        job: &Job,
        pool: u32,
        backup: bool,
    ) -> Result<(), E> {
        self.pool_suits(registry, &job.template, pool)?;
        let spec = &registry
            .contract
            .get(&job.template)
            .ok_or(E::UnknownItem)?
            .spec;
        if job.kind == ContractKind::Batch {
            return if backup { Err(E::NoBackupPool) } else { Ok(()) };
        }
        if spec.backup_required && !backup {
            return Err(E::BackupRequired);
        }
        let elsewhere = self.pools().iter().any(|p| {
            p.number != pool
                && registry
                    .os
                    .get(&p.system)
                    .is_some_and(|o| o.spec.role == Role::Storage)
        });
        if backup && !elsewhere {
            return Err(E::NoBackupPool);
        }
        Ok(())
    }

    /// Takes an offer on as it stands. A renewal carries on where its
    /// contract is, whatever pool is named.
    pub(crate) fn accept_offer(
        &mut self,
        ground: &mut Ground<'_>,
        number: u32,
        pool: u32,
        backup: bool,
    ) -> Result<(), E> {
        let offer = self.offer(number).ok_or(E::UnknownOffer)?;
        if offer.biddable {
            return Err(E::MustBid);
        }
        if let Source::Renewal(of) = offer.source {
            let job = offer.job.clone();
            let contract = self.jobs.contracts.get_mut(&of).ok_or(E::UnknownContract)?;
            contract.ends_day += u32::from(job.months) * 30;
            let (client, template) = (job.client.clone(), job.template.clone());
            contract.job.pay = job.pay;
            contract.job.months = job.months;
            contract.asked = false;
            self.jobs.offers.retain(|o| o.number != number);
            let name = ground.registry.name_of(&template).unwrap_or_default();
            self.tell(ground.date, &client, name, Event::JobRenewed);
            return Ok(());
        }
        let job = offer.job.clone();
        self.check_terms_of_taking(ground.registry, &job, pool, backup)?;
        self.jobs.offers.retain(|o| o.number != number);
        self.take_on(ground, job, pool, backup);
        Ok(())
    }

    /// Puts a price forward. The answer comes some hours later.
    pub(crate) fn bid(
        &mut self,
        ground: &mut Ground<'_>,
        number: u32,
        percent: u16,
        pool: u32,
        backup: bool,
    ) -> Result<(), E> {
        let offer = self.offer(number).ok_or(E::UnknownOffer)?;
        if !offer.biddable {
            return Err(E::NoBidding);
        }
        if offer.bid.is_some() {
            return Err(E::BidPending);
        }
        if percent < BID_RANGE.0 || percent > BID_RANGE.1 || !percent.is_multiple_of(BID_STEP) {
            return Err(E::BadBid);
        }
        self.check_terms_of_taking(ground.registry, &offer.job.clone(), pool, backup)?;
        let hours = between(&mut self.jobs.rng, ANSWER_HOURS.0, ANSWER_HOURS.1);
        let answers_at = ground.now + u64::from(hours) * 60;
        if let Some(offer) = self.jobs.offers.iter_mut().find(|o| o.number == number) {
            offer.bid = Some(Bid {
                percent,
                answers_at,
                pool,
                backup,
            });
        }
        Ok(())
    }

    /// Turns an offer away, or takes a bid back.
    pub(crate) fn decline_offer(&mut self, number: u32) -> Result<(), E> {
        self.offer(number).ok_or(E::UnknownOffer)?;
        self.jobs.offers.retain(|o| o.number != number);
        Ok(())
    }

    fn answer_bid(&mut self, ground: &mut Ground<'_>, number: u32) {
        let Some(at) = self.jobs.offers.iter().position(|o| o.number == number) else {
            return;
        };
        let offer = self.jobs.offers.remove(at);
        let Some(bid) = offer.bid else {
            return;
        };
        let mut job = offer.job;
        let chance = self.bid_chance(&job.client, bid.percent);
        let name = ground
            .registry
            .name_of(&job.template)
            .unwrap_or_default()
            .to_owned();
        // The pool may have changed its system while they thought it over.
        let suits = self
            .pool_suits(ground.registry, &job.template, bid.pool)
            .is_ok();
        if self.jobs.rng.below(100) >= chance || !suits {
            self.tell(ground.date, &job.client, &name, Event::BidLost);
            return;
        }
        job.pay = Money::from_cents(job.pay.cents() * i64::from(bid.percent) / 100);
        self.tell(ground.date, &job.client, &name, Event::BidWon);
        self.take_on(ground, job, bid.pool, bid.backup);
    }

    /// Starts a contract. What it needs is set aside as room allows.
    fn take_on(&mut self, ground: &mut Ground<'_>, job: Job, pool: u32, backup: bool) {
        let number = self.jobs.next_number();
        let batch = job.kind == ContractKind::Batch;
        let contract = Contract {
            number,
            state: if batch {
                ContractState::Active
            } else {
                ContractState::Setup
            },
            pool,
            backup,
            places: vec![Unit::default(); usize::from(job.units)],
            since: ground.date,
            accepted_day: self.day,
            ends_day: 0,
            due: if batch {
                ground.now + u64::from(job.hours) * 60
            } else {
                0
            },
            taken: ground.now,
            done: 0,
            last_hour: 0,
            overdue: false,
            period_day: self.day,
            down_unit_minutes: 0,
            down_now: 0,
            down_streak: 0,
            slow_hours: 0,
            slow_now: false,
            day_down: 0,
            pay_remainder: 0,
            setup_wait: SETUP_MINUTES,
            asked: false,
            job,
        };
        self.jobs
            .accounts
            .entry(contract.job.client.clone())
            .or_default();
        self.jobs.contracts.insert(number, contract);
        self.place_units(ground.registry, ground.plant);
    }
}
