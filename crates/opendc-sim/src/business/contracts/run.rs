//! Contracts under way: finding room, keeping to agreements, getting batch
//! work done, paying, and how each one ends.

use std::collections::BTreeMap;

use opendc_data::defs::{ContractKind, Media, Role};
use opendc_data::{Id, Registry};

use super::{Contract, ContractState, MAX_REGARD, Source, unit_demand, whole_server};
use crate::business::pools::{Resources, mounted};
use crate::business::{Business, Event, Ground, SAMPLE_MINUTES};
use crate::plant::{Network, Plant};
use crate::server::ArrayRole;
use crate::{CommandError as E, Money};

const DAYS_PER_MONTH: u32 = 30;
const DAYS_PER_YEAR: u128 = 365;
const MINUTES_PER_DAY: u64 = 24 * 60;
/// Downtime without a break after which a client may give up, and the chance
/// in percent that they do on each such day.
const LONG_OUTAGE_MINUTES: u32 = 24 * 60;
const GIVE_UP_PERCENT: u32 = 35;
/// How long data takes to come back from backups.
const RESTORE_MINUTES: u64 = 8 * 60;
/// A hosting contract that is ended early costs this many days' pay.
pub const EXIT_FEE_DAYS: i64 = 14;
/// Batch work loses this share of its pay for each hour it is late, and is
/// called off this many hours late.
pub const LATE_PERCENT_AN_HOUR: u64 = 2;
pub const LATE_HOURS: u64 = 36;
/// The bonus in percent for batch work done with at least this share of its
/// time to spare. The best that applies is paid.
pub const EARLY_BONUS: [(u64, u8); 2] = [(50, 10), (25, 5)];
/// How much of the range between idle and full power a server draws when all
/// its processors do batch work, in percent. Drives and memory stay quieter.
const BATCH_POWER_PERCENT: u64 = 70;
/// How long before the end a client is asked about carrying on.
const RENEWAL_DAYS: u32 = 10;
/// How warmly a client must think of the company to want more of it, and the
/// chance in percent that they then ask.
const MORE_REGARD: u16 = 600;
const MORE_PERCENT: u32 = 40;

/// What becomes of a client's regard.
const EARLY: i32 = 200;
const ON_TIME: i32 = 140;
const LATE: i32 = -100;
const FAILED: i32 = -300;
const MISSED: i32 = -100;
const CLEAN_PERIOD: i32 = 30;
const RESTORED: i32 = -60;

fn pay_out(ground: &mut Ground<'_>, ledger: &mut Money, amount: Money) {
    *ledger = ledger.plus(amount);
    ground.company.cash = ground.company.cash.plus(amount);
}

impl Business {
    fn regard(&mut self, client: &str, change: i32) {
        let account = self.jobs.accounts.entry(client.to_owned()).or_default();
        let new = i32::from(account.regard) + change;
        account.regard = new.clamp(0, i32::from(MAX_REGARD)) as u16;
    }

    fn job_name(registry: &Registry, template: &Id) -> String {
        registry.name_of(template).unwrap_or_default().to_owned()
    }

    fn standing_of(registry: &Registry, template: &Id) -> i64 {
        registry
            .contract
            .get(template)
            .map_or(1, |t| i64::from(t.spec.standing))
    }

    /// Where one more unit of a contract could go, with its backups.
    fn lodging_for(&self, registry: &Registry, plant: &Plant, contract: &Contract) -> Option<u32> {
        let candidates = self
            .members
            .iter()
            .filter(|&(&g, m)| m.pool == contract.pool && mounted(plant, g) && !self.broken(g));
        if whole_server(registry, &contract.job) {
            return candidates
                .filter(|&(&g, _)| self.suits_dedicated(g, &contract.job.size))
                .min_by_key(|&(&g, m)| (m.install_left > 0, m.cores, m.memory_gb, g))
                .map(|(&g, _)| g);
        }
        let wanted = unit_demand(registry, &contract.job);
        // Spread them out: the emptiest first, ready ones before others.
        candidates
            .filter_map(|(&g, m)| {
                let room = self.room_on(registry, g);
                let taken = self.taken_on(registry, g);
                let free = room.memory_mb.saturating_sub(taken.memory_mb);
                (wanted.fits(taken, room) && m.fits_a_node(wanted)).then_some((
                    m.install_left == 0,
                    free,
                    std::cmp::Reverse(g),
                ))
            })
            .max()
            .map(|(_, _, g)| g.0)
    }

    /// Sets room aside for whatever is still without it.
    pub(in crate::business) fn place_units(&mut self, registry: &Registry, plant: &Plant) {
        let numbers: Vec<u32> = self.jobs.contracts.keys().copied().collect();
        for number in numbers {
            let Some(contract) = self.jobs.contracts.get(&number) else {
                continue;
            };
            for at in 0..contract.places.len() {
                let Some(contract) = self.jobs.contracts.get(&number) else {
                    break;
                };
                if contract.places[at].host.is_none() {
                    let Some(host) = self.lodging_for(registry, plant, contract) else {
                        break;
                    };
                    if let Some(c) = self.jobs.contracts.get_mut(&number) {
                        c.places[at].host = Some(host);
                    }
                }
                let Some(contract) = self.jobs.contracts.get(&number) else {
                    break;
                };
                if contract.backup && contract.places[at].backup.is_none() {
                    let size = &contract.job.size;
                    let gb = size.disk_gb();
                    let pool = contract.pool;
                    let host = contract.places[at].host;
                    let place = self.backup_place_apart(registry, plant, gb, pool, host);
                    if let Some((at_gear, solid)) = place
                        && let Some(c) = self.jobs.contracts.get_mut(&number)
                    {
                        c.places[at].backup = Some((at_gear, gb, solid));
                    }
                }
            }
        }
    }

    /// How many of a job's units a pool has room for as things stand, up to
    /// all of them.
    pub fn room_for_job(
        &self,
        registry: &Registry,
        plant: &Plant,
        job: &super::Job,
        pool: u32,
    ) -> u16 {
        let mut trial = self.clone();
        let number = u32::MAX;
        trial.jobs.contracts.insert(
            number,
            Contract {
                number,
                job: job.clone(),
                state: ContractState::Setup,
                pool,
                backup: false,
                places: vec![super::Unit::default(); usize::from(job.units)],
                since: opendc_data::Date::new(2000, 1, 1).expect("a date"),
                accepted_day: 0,
                ends_day: 0,
                due: 0,
                taken: 0,
                done: 0,
                last_hour: 0,
                overdue: false,
                period_day: 0,
                down_unit_minutes: 0,
                down_now: 0,
                down_streak: 0,
                slow_hours: 0,
                slow_now: false,
                day_down: 0,
                pay_remainder: 0,
                setup_wait: 0,
                asked: true,
            },
        );
        trial.place_units(registry, plant);
        trial
            .jobs
            .contracts
            .get(&number)
            .map_or(0, |c| c.placed() as u16)
    }

    /// Starts those that are ready, and notes what is out of service.
    pub(in crate::business) fn watch_contracts(
        &mut self,
        ground: &mut Ground<'_>,
        network: &Network,
    ) {
        let step = SAMPLE_MINUTES;
        let broken = self.out_of_service();
        let mut ready = Vec::new();
        for contract in self.jobs.contracts.values_mut() {
            if contract.job.kind == ContractKind::Batch {
                continue;
            }
            let members = &self.members;
            let down = contract
                .places
                .iter()
                .filter(|u| {
                    let up = u.host.is_some_and(|host| {
                        network.online.contains_key(&host)
                            && !broken.contains(&host)
                            && members.get(&host).is_some_and(|m| m.install_left == 0)
                    });
                    let copied = !contract.backup
                        || contract.state == ContractState::Active
                        || u.backup.is_some();
                    !(up && copied)
                })
                .count() as u16;
            contract.down_now = down;
            match contract.state {
                ContractState::Setup if down == 0 => {
                    contract.setup_wait = contract.setup_wait.saturating_sub(step as u16);
                    if contract.setup_wait == 0 {
                        ready.push(contract.number);
                    }
                }
                ContractState::Setup => {}
                ContractState::Active => {
                    let lost = u64::from(down) * u64::from(step);
                    contract.down_unit_minutes += lost;
                    contract.day_down += lost;
                    if down == 0 {
                        contract.down_streak = 0;
                    } else {
                        contract.down_streak = contract.down_streak.saturating_add(step);
                    }
                }
            }
        }
        let day = self.day;
        for number in ready {
            let Some(contract) = self.jobs.contracts.get_mut(&number) else {
                continue;
            };
            contract.state = ContractState::Active;
            contract.since = ground.date;
            contract.period_day = day;
            contract.ends_day = day + u32::from(contract.job.months) * DAYS_PER_MONTH;
            let (client, template) = (contract.job.client.clone(), contract.job.template.clone());
            let name = Self::job_name(ground.registry, &template);
            self.tell(ground.date, &client, &name, Event::JobStarted);
        }
    }

    /// What a server's processors have to spare right now, as compute score,
    /// and the memory free on each of its nodes.
    pub(super) fn spare_compute(&self, registry: &Registry, gear: u32) -> (u64, u32) {
        let Some(member) = self.members.get(&gear) else {
            return (0, 0);
        };
        let Some(pool) = self.pool(member.pool) else {
            return (0, 0);
        };
        let kept = registry
            .os
            .get(&pool.system)
            .map_or(0, |o| o.spec.memory_gb);
        let nodes = u32::from(member.nodes.max(1));
        let reachable = if nodes > 1 {
            u64::from(member.wired)
        } else {
            1
        };
        let compute = u64::from(member.compute) * reachable / u64::from(nodes);
        let free_gb = (member.memory_gb / nodes).saturating_sub(kept);
        if registry
            .os
            .get(&pool.system)
            .is_some_and(|o| o.spec.role == Role::BareMetal)
        {
            // Whole servers: whatever has no tenant is free.
            let tenants = self.hosted(gear).count() + self.contract_units_on(gear);
            let places = u64::from(member.places()).max(1);
            let free = places.saturating_sub(tenants as u64);
            return (compute * free / places, free_gb);
        }
        let load = self.traffic.hosts.get(&gear);
        let used_milli = load.map_or(0, |l| l.used_cpu_milli);
        let threads = u64::from(member.threads) * 1000;
        let idle = threads
            .saturating_sub(u64::from(member.raid_threads) * u64::from(nodes) * 1000)
            .saturating_sub(used_milli);
        let used_gb = load.map_or(0, |l| l.used_memory_mb).div_ceil(1024);
        let used_gb = u32::try_from(used_gb).unwrap_or(u32::MAX) / nodes;
        (
            compute * idle / threads.max(1),
            free_gb.saturating_sub(used_gb),
        )
    }

    /// What a server has to spare for batch work: its compute score, or for
    /// training the AI score of its cards, in the share that is idle, and
    /// its free memory.
    pub(super) fn spare_power(&self, registry: &Registry, gear: u32, ai: bool) -> (u64, u32) {
        let (compute, free_gb) = self.spare_compute(registry, gear);
        if !ai {
            return (compute, free_gb);
        }
        let Some(member) = self.members.get(&gear) else {
            return (0, 0);
        };
        let full = u64::from(member.compute);
        if full == 0 {
            return (0, free_gb);
        }
        (u64::from(member.ai) * compute / full, free_gb)
    }

    /// An hour of batch work on whatever pools are not using, and the power it
    /// takes. The most pressing job goes first.
    pub(in crate::business) fn run_batch(&mut self, ground: &mut Ground<'_>, network: &Network) {
        let mut queue: Vec<(u64, u32)> = self
            .jobs
            .contracts
            .values()
            .filter(|c| c.job.kind == ContractKind::Batch)
            .map(|c| (c.due, c.number))
            .collect();
        queue.sort_unstable();
        // What each server still has to give this hour, and has given: in
        // compute score, and for training in the AI score of its cards.
        let mut spare: BTreeMap<(u32, bool), (u64, u32)> = BTreeMap::new();
        let mut given: BTreeMap<(u32, bool), u64> = BTreeMap::new();
        let mut done = Vec::new();
        for (_, number) in queue {
            let Some(contract) = self.jobs.contracts.get(&number) else {
                continue;
            };
            let template = ground.registry.contract.get(&contract.job.template);
            let memory = template.map_or(0, |t| t.spec.memory_gb);
            let ai = template.is_some_and(|t| t.spec.ai);
            let mut left = contract.job.work.saturating_sub(contract.done);
            let mut worked = 0;
            let servers: Vec<u32> = self
                .members
                .iter()
                .filter(|&(&gear, m)| {
                    m.pool == contract.pool
                        && m.install_left == 0
                        && network.online.contains_key(&gear)
                        && !self.broken(gear)
                })
                .map(|(&gear, _)| gear)
                .collect();
            for gear in servers {
                if left == 0 {
                    break;
                }
                let room = *spare
                    .entry((gear, ai))
                    .or_insert_with(|| self.spare_power(ground.registry, gear, ai));
                if room.0 == 0 || room.1 < memory {
                    continue;
                }
                let take = room.0.min(left);
                left -= take;
                worked += take;
                spare.insert((gear, ai), (room.0 - take, room.1 - memory));
                *given.entry((gear, ai)).or_default() += take;
            }
            if let Some(contract) = self.jobs.contracts.get_mut(&number) {
                contract.done += worked;
                contract.last_hour = worked;
                if left == 0 {
                    done.push(number);
                }
            }
        }
        let mut work: BTreeMap<u32, u8> = BTreeMap::new();
        for ((gear, ai), amount) in given {
            let full = self
                .members
                .get(&gear)
                .map_or(1, |m| u64::from(if ai { m.ai } else { m.compute }).max(1));
            let percent = (amount * BATCH_POWER_PERCENT).div_ceil(full).min(100) as u8;
            let most = work.entry(gear).or_default();
            *most = (*most).max(percent);
        }
        ground.plant.set_work(&work);
        for number in done {
            self.finish_batch(ground, number);
        }
        self.check_deadlines(ground);
    }

    fn finish_batch(&mut self, ground: &mut Ground<'_>, number: u32) {
        let Some(contract) = self.jobs.contracts.remove(&number) else {
            return;
        };
        let job = &contract.job;
        let full = job.pay.cents().max(0) as u64;
        let time = contract.due.saturating_sub(contract.taken).max(1);
        let (paid, regard, standing) = if ground.now <= contract.due {
            let to_spare = (contract.due - ground.now) * 100 / time;
            let bonus = EARLY_BONUS
                .iter()
                .find(|&&(share, _)| to_spare >= share)
                .map_or(0, |&(_, percent)| u64::from(percent));
            let regard = if bonus > 0 { EARLY } else { ON_TIME };
            (full * (100 + bonus) / 100, regard, 1000)
        } else {
            let hours = (ground.now - contract.due).div_ceil(60);
            let off = (hours * LATE_PERCENT_AN_HOUR).min(100);
            (full * (100 - off) / 100, LATE, -300)
        };
        let paid = Money::from_cents(i64::try_from(paid).unwrap_or(i64::MAX));
        pay_out(ground, &mut self.books.today.contracts, paid);
        let weight = Self::standing_of(ground.registry, &job.template);
        self.credit(weight * standing);
        self.regard(&job.client, regard);
        if let Some(account) = self.jobs.accounts.get_mut(&job.client) {
            account.completed = account.completed.saturating_add(1);
        }
        let name = Self::job_name(ground.registry, &job.template);
        self.tell(ground.date, &job.client, &name, Event::JobDone);
        self.ask_for_more(ground, &job.template, &job.client);
    }

    fn check_deadlines(&mut self, ground: &mut Ground<'_>) {
        let mut late = Vec::new();
        let mut hopeless = Vec::new();
        for contract in self.jobs.contracts.values_mut() {
            if contract.job.kind != ContractKind::Batch || ground.now <= contract.due {
                continue;
            }
            if ground.now > contract.due + LATE_HOURS * 60 {
                hopeless.push(contract.number);
            } else if !contract.overdue {
                contract.overdue = true;
                late.push((contract.job.client.clone(), contract.job.template.clone()));
            }
        }
        for (client, template) in late {
            let name = Self::job_name(ground.registry, &template);
            self.tell(ground.date, &client, &name, Event::JobLate);
        }
        for number in hopeless {
            self.fail_contract(ground, number, Event::JobFailed);
        }
    }

    /// The next to have a whole server gets a clean machine.
    fn wipe_left(&mut self, registry: &Registry, contract: &Contract) {
        if contract.state != ContractState::Active || !whole_server(registry, &contract.job) {
            return;
        }
        for host in contract.places.iter().filter_map(|u| u.host) {
            if self.hosted(host).next().is_none() && self.contract_units_on(host) == 0 {
                self.wipe(registry, host);
            }
        }
    }

    /// A contract ends badly.
    fn fail_contract(&mut self, ground: &mut Ground<'_>, number: u32, event: Event) {
        let Some(contract) = self.jobs.contracts.remove(&number) else {
            return;
        };
        self.wipe_left(ground.registry, &contract);
        let job = &contract.job;
        let weight = Self::standing_of(ground.registry, &job.template);
        self.credit(-2000 * weight);
        self.regard(&job.client, FAILED);
        if let Some(account) = self.jobs.accounts.get_mut(&job.client) {
            account.failed = account.failed.saturating_add(1);
        }
        let name = Self::job_name(ground.registry, &job.template);
        self.tell(ground.date, &job.client, &name, event);
    }

    /// What ending a contract now would cost.
    pub fn exit_fee(&self, number: u32) -> Money {
        match self.contract(number) {
            Some(c) if c.state == ContractState::Active && c.job.kind != ContractKind::Batch => {
                Money::from_cents(c.job.pay.cents() * 12 * EXIT_FEE_DAYS / 365)
            }
            _ => Money::ZERO,
        }
    }

    /// The player walks away from a contract.
    pub(crate) fn cancel_contract(
        &mut self,
        ground: &mut Ground<'_>,
        number: u32,
    ) -> Result<(), E> {
        if self.contract(number).is_none() {
            return Err(E::UnknownContract);
        }
        let fee = self.exit_fee(number);
        self.books.today.credits = self.books.today.credits.plus(fee);
        ground.company.cash = ground.company.cash.minus(fee);
        self.fail_contract(ground, number, Event::JobCancelled);
        Ok(())
    }

    /// Settles the period of an agreement that has run for some days.
    fn close_period(&mut self, ground: &mut Ground<'_>, number: u32, days: u32) {
        let Some(contract) = self.jobs.contracts.get_mut(&number) else {
            return;
        };
        let down = contract.downtime();
        contract.down_unit_minutes = 0;
        let slow = std::mem::take(&mut contract.slow_hours);
        contract.period_day += days;
        let job = contract.job.clone();
        let Some(sla) = job.sla.as_ref().and_then(|s| ground.registry.sla.get(s)) else {
            return;
        };
        let allowed =
            u64::from(days) * MINUTES_PER_DAY * u64::from(10_000 - sla.spec.uptime_bp) / 10_000;
        let owed = sla
            .spec
            .credits
            .iter()
            .rev()
            .find(|c| down > allowed * u64::from(c.over))
            .map(|c| i64::from(c.percent));
        let Some(percent) = owed else {
            // Slowness is not in the agreement, but it is remembered.
            let change = if u32::from(slow) > days * 2 {
                MISSED / 2
            } else {
                CLEAN_PERIOD
            };
            self.regard(&job.client, change);
            return;
        };
        let credit = Money::from_cents(
            job.pay.cents() * percent / 100 * i64::from(days) / i64::from(DAYS_PER_MONTH),
        );
        self.books.today.credits = self.books.today.credits.plus(credit);
        ground.company.cash = ground.company.cash.minus(credit);
        let weight = Self::standing_of(ground.registry, &job.template);
        self.credit(-1000 * weight);
        self.regard(&job.client, MISSED);
        let name = Self::job_name(ground.registry, &job.template);
        self.tell(ground.date, &job.client, &name, Event::SlaMissed);
    }

    /// The day's reckoning for every contract.
    pub(in crate::business) fn end_contract_day(&mut self, ground: &mut Ground<'_>) {
        let numbers: Vec<u32> = self.jobs.contracts.keys().copied().collect();
        for number in numbers {
            let day = self.day;
            let Some(contract) = self.jobs.contracts.get_mut(&number) else {
                continue;
            };
            if contract.job.kind == ContractKind::Batch {
                continue;
            }
            let template = contract.job.template.clone();
            if contract.state == ContractState::Setup {
                let limit = ground
                    .registry
                    .contract
                    .get(&template)
                    .map_or(0, |t| u32::from(t.spec.start_days));
                if day + 1 >= contract.accepted_day + limit {
                    self.fail_contract(ground, number, Event::JobWithdrawn);
                }
                continue;
            }
            // The day's pay, less the time that was lost.
            let units = u64::from(contract.job.units.max(1));
            let whole = units * MINUTES_PER_DAY;
            let up = whole.saturating_sub(std::mem::take(&mut contract.day_down));
            let amount = contract.job.pay.cents().max(0) as u128 * 12 * u128::from(up);
            let total = amount + u128::from(contract.pay_remainder);
            let divisor = DAYS_PER_YEAR * u128::from(whole);
            contract.pay_remainder = u32::try_from(total % divisor).unwrap_or(0);
            let pay = Money::from_cents(i64::try_from(total / divisor).unwrap_or(i64::MAX));
            let (client, streak, ends, period, asked) = (
                contract.job.client.clone(),
                contract.down_streak,
                contract.ends_day,
                contract.period_day,
                contract.asked,
            );
            pay_out(ground, &mut self.books.today.contracts, pay);
            let ran = day + 1 - period.min(day);
            if day + 1 >= ends {
                self.close_period(ground, number, ran);
                self.complete(ground, number);
                continue;
            }
            if ran >= DAYS_PER_MONTH {
                self.close_period(ground, number, ran);
            }
            if streak >= LONG_OUTAGE_MINUTES && self.jobs.rng.below(100) < GIVE_UP_PERCENT {
                self.fail_contract(ground, number, Event::JobLost);
                continue;
            }
            if !asked && day + RENEWAL_DAYS >= ends {
                if let Some(contract) = self.jobs.contracts.get_mut(&number) {
                    contract.asked = true;
                }
                self.offer_renewal(ground, number, &client);
            }
        }
        self.expire_offers();
    }

    /// A term has run its course.
    fn complete(&mut self, ground: &mut Ground<'_>, number: u32) {
        let Some(contract) = self.jobs.contracts.remove(&number) else {
            return;
        };
        self.wipe_left(ground.registry, &contract);
        let job = &contract.job;
        let weight = Self::standing_of(ground.registry, &job.template);
        self.credit(weight * 1000);
        self.regard(&job.client, ON_TIME);
        if let Some(account) = self.jobs.accounts.get_mut(&job.client) {
            account.completed = account.completed.saturating_add(1);
        }
        let name = Self::job_name(ground.registry, &job.template);
        self.tell(ground.date, &job.client, &name, Event::JobEnded);
        self.ask_for_more(ground, &job.template, &job.client);
    }

    /// A client who has been well served may offer to carry on.
    fn offer_renewal(&mut self, ground: &mut Ground<'_>, number: u32, client: &str) {
        let regard = self.account(client).map_or(0, |a| a.regard);
        if regard < 400 || self.jobs.rng.below(100) >= u32::from(regard) / 10 {
            return;
        }
        let Some(contract) = self.contract(number) else {
            return;
        };
        let mut job = contract.job.clone();
        let ends = contract.ends_day;
        // Those who think well of the company pay a little more to stay.
        let percent = 95 + i64::from(regard) / 100;
        job.pay = Money::from_cents(job.pay.cents() * percent / 100);
        let name = Self::job_name(ground.registry, &job.template);
        self.post(ground.registry, job, Source::Renewal(number));
        if let Some(offer) = self.jobs.offers.last_mut() {
            offer.expires_day = ends;
        }
        self.tell(ground.date, client, &name, Event::RenewalOffered);
    }

    /// A happy client may bring more work straight to the company.
    fn ask_for_more(&mut self, ground: &mut Ground<'_>, template: &Id, client: &str) {
        let regard = self.account(client).map_or(0, |a| a.regard);
        if regard < MORE_REGARD || self.jobs.rng.below(100) >= MORE_PERCENT {
            return;
        }
        let Some(mut job) = self.draw_job(ground.registry, template, Some(client.to_owned()))
        else {
            return;
        };
        // More than before, and for a little better pay.
        job.pay = Money::from_cents(job.pay.cents() * 108 / 100);
        let name = Self::job_name(ground.registry, template);
        self.post(ground.registry, job, Source::Direct);
        self.tell(ground.date, client, &name, Event::DirectOffer);
    }

    /// What becomes of contracts when an array on a server is lost.
    pub(in crate::business) fn lose_contract_data(
        &mut self,
        ground: &mut Ground<'_>,
        loss: crate::business::storage::Loss,
    ) {
        let gear = loss.gear;
        let primary = loss.role == ArrayRole::Primary;
        let apart = self.keeps_backups_apart(gear);
        let numbers: Vec<u32> = self.jobs.contracts.keys().copied().collect();
        for number in numbers {
            let Some(contract) = self.jobs.contracts.get_mut(&number) else {
                continue;
            };
            let size = contract.job.size;
            let uses = crate::business::storage::keeps_on(&size, loss.media, loss.nvme);
            let whole = whole_server(ground.registry, &contract.job);
            let (mut restored, mut gone) = (0u64, 0u64);
            for unit in &mut contract.places {
                if primary
                    && unit.host == Some(gear)
                    && (whole || uses)
                    && (whole || loss.hits(&mut self.jobs.rng))
                {
                    if unit.backup.is_some_and(|(at, ..)| at != gear) {
                        restored += 1;
                    } else {
                        gone += 1;
                    }
                }
                // Copies kept here have to be made again somewhere.
                if apart != primary
                    && unit.backup.is_some_and(|(at, _, solid)| {
                        at == gear && solid == (loss.media == Media::Ssd)
                    })
                    && loss.hits(&mut self.jobs.rng)
                {
                    unit.backup = None;
                }
            }
            if restored + gone == 0 {
                continue;
            }
            if contract.state == ContractState::Setup {
                continue;
            }
            contract.down_unit_minutes += restored * RESTORE_MINUTES;
            contract.day_down = (contract.day_down + restored * RESTORE_MINUTES)
                .min(u64::from(contract.job.units) * MINUTES_PER_DAY);
            let (client, template, pay) = (
                contract.job.client.clone(),
                contract.job.template.clone(),
                contract.job.pay,
            );
            let name = Self::job_name(ground.registry, &template);
            if gone == 0 {
                self.regard(&client, RESTORED);
                self.tell(ground.date, &client, &name, Event::Restored);
                continue;
            }
            // A month's pay is owed, and they may well leave.
            self.books.today.credits = self.books.today.credits.plus(pay);
            ground.company.cash = ground.company.cash.minus(pay);
            self.tell(ground.date, &client, &name, Event::DataLost);
            if self.jobs.rng.below(100) < 60 {
                self.fail_contract(ground, number, Event::JobLost);
            } else {
                let weight = Self::standing_of(ground.registry, &template);
                self.credit(-2000 * weight);
                self.regard(&client, FAILED);
            }
        }
    }

    /// Resources that a contract's units use at an hour on a shared server.
    pub(in crate::business) fn contract_use(
        &self,
        registry: &Registry,
        gear: u32,
        hour: u32,
    ) -> (Resources, u64, Vec<u32>) {
        let mut used = Resources::default();
        let mut backups = 0;
        let mut tenants = Vec::new();
        let day = self.day;
        for contract in self.jobs.contracts.values() {
            let Some(spec) = registry.contract.get(&contract.job.template) else {
                continue;
            };
            let spec = &spec.spec;
            for unit in &contract.places {
                if let Some((at, gb, _)) = unit.backup
                    && at == gear
                {
                    backups += u64::from(gb) / 2;
                }
                if unit.host != Some(gear)
                    || contract.state != ContractState::Active
                    || spec.role == Role::BareMetal
                {
                    continue;
                }
                let sold = unit_demand(registry, &contract.job);
                let curve = u64::from(crate::business::hour_percent(hour, spec.peak_hour));
                // Disks start a third as full as they will get.
                let age = day.saturating_sub(contract.accepted_day).min(180);
                let full = u64::from(spec.disk_percent) * u64::from(180 + 2 * age) / (3 * 180);
                used.add(Resources {
                    cpu_milli: sold.cpu_milli * u64::from(spec.cpu_percent) * curve / 10_000,
                    memory_mb: sold.memory_mb * u64::from(spec.memory_percent) / 100,
                    ssd_gb: sold.ssd_gb * full / 100,
                    hdd_gb: sold.hdd_gb * full / 100,
                    nvme_gb: sold.nvme_gb * full / 100,
                });
                tenants.push(contract.number);
            }
        }
        (used, backups, tenants)
    }

    /// The traffic of contract units this hour: which contract, which server
    /// and how much, in kilobits a second.
    pub(in crate::business) fn contract_flows(
        &self,
        registry: &Registry,
        network: &Network,
        hour: u32,
    ) -> Vec<(u32, u32, u64)> {
        let mut flows = Vec::new();
        for contract in self.jobs.contracts.values() {
            let Some(spec) = registry.contract.get(&contract.job.template) else {
                continue;
            };
            if contract.state != ContractState::Active {
                continue;
            }
            let curve = u64::from(crate::business::hour_percent(hour, spec.spec.peak_hour));
            let kbps = u64::from(spec.spec.unit_kbps) * curve / 100;
            for host in contract.places.iter().filter_map(|u| u.host) {
                if network.online.contains_key(&host) {
                    flows.push((contract.number, host, kbps));
                }
            }
        }
        flows
    }

    /// Notes which contracts found things slow in the hour just measured.
    pub(in crate::business) fn slow_contracts(&mut self, numbers: &[u32]) {
        for contract in self.jobs.contracts.values_mut() {
            contract.slow_now = numbers.contains(&contract.number);
            contract.slow_hours += u16::from(contract.slow_now);
        }
    }
}
