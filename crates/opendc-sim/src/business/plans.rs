//! What is for sale: the plans the company offers, their price books, and what
//! the market thinks they are worth.

use opendc_data::defs::{ProductKind, Sizing, Upgrades};
use opendc_data::{Id, Registry};
use serde::{Deserialize, Serialize};

use super::{Business, units_of};
use crate::command::valid_name;
use crate::{CommandError as E, Money};

pub const MAX_PLANS: usize = 60;
const MAX_PRICE: i64 = 100_000_000;
const MAX_DISCOUNT: u8 = 90;
const MAX_PROMO_DAYS: u16 = 365;

/// An add-on that a plan offers, with its monthly price.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanAddon {
    pub addon: Id,
    pub price: Money,
}

/// A sales promotion: money off the first months for those who sign up while
/// it runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Promo {
    pub percent: u8,
    pub months: u8,
    /// Days it has left to run.
    pub days_left: u16,
}

/// Everything that defines a plan. A client keeps a copy of what they signed up
/// for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanTerms {
    pub name: String,
    pub product: ProductKind,
    /// For a service, which one.
    pub service: Option<Id>,
    /// The pool it is sold from. Colocation has none.
    pub pool: Option<u32>,
    pub size: Sizing,
    /// A month.
    pub price: Money,
    pub setup: Money,
    /// For each terabyte over the included traffic.
    pub overage_tb: Money,
    /// Burstable: a month, for each megabit a second that the 95th percentile
    /// is over the committed rate.
    pub overage_mbps: Money,
    /// Colocation: for each kilowatt hour over the included power.
    pub overage_kwh: Money,
    pub addons: Vec<PlanAddon>,
    /// What more of each resource costs, for those who need more than the
    /// plan has.
    pub upgrades: Upgrades,
    /// Whether those who want less may have it cut down, for less.
    pub sell_smaller: bool,
    /// Percent off for paying three months at a time.
    pub quarterly_discount: u8,
    /// Percent off for signing up for a year.
    pub annual_discount: u8,
    pub promo: Option<Promo>,
    /// The most clients it may have at once. Zero is no limit.
    pub limit: u16,
    /// Whether the player accepts each order.
    pub approval: bool,
    pub on_sale: bool,
    /// In what a client holds: whether they insist on a management
    /// controller that can be reached. A plan on sale never does.
    #[serde(default)]
    pub needs_management: bool,
    /// In what a client holds: whether they require their traffic to pass a
    /// firewall made for it. A plan on sale never does.
    #[serde(default)]
    pub needs_firewall: bool,
}

impl PlanTerms {
    /// Percent off for a term in months.
    pub fn discount(&self, months: u8) -> u8 {
        match months {
            12.. => self.annual_discount,
            3..12 => self.quarterly_discount,
            _ => 0,
        }
    }

    pub fn addon(&self, id: &Id) -> Option<&PlanAddon> {
        self.addons.iter().find(|a| &a.addon == id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub number: u32,
    pub terms: PlanTerms,
}

/// A new plan as a template has it, not yet tied to a pool.
pub fn terms_from_template(registry: &Registry, template: &Id) -> Option<PlanTerms> {
    let entry = registry.plan_template.get(template)?;
    let spec = &entry.spec;
    let cents = Money::from_cents;
    Some(PlanTerms {
        name: entry.name.clone(),
        product: spec.product,
        service: spec.service.clone(),
        pool: None,
        size: spec.size,
        price: cents(spec.price_cents),
        setup: cents(spec.setup_cents),
        overage_tb: cents(spec.overage_tb_cents),
        overage_mbps: cents(spec.overage_mbps_cents),
        overage_kwh: cents(spec.overage_kwh_cents),
        addons: spec
            .addons
            .iter()
            .map(|a| PlanAddon {
                addon: a.addon.clone(),
                price: cents(a.price_cents),
            })
            .collect(),
        upgrades: spec.upgrades,
        sell_smaller: spec.sell_smaller,
        quarterly_discount: 5,
        annual_discount: 12,
        promo: None,
        limit: 0,
        approval: false,
        on_sale: true,
        needs_management: false,
        needs_firewall: false,
    })
}

/// The going monthly rate for something of a size, without add-ons.
pub fn rate_of(
    registry: &Registry,
    product: ProductKind,
    service: Option<&Id>,
    size: &Sizing,
) -> Money {
    let per = |amount: u32, unit: i64, cents: i64| i64::from(amount).saturating_mul(cents) / unit;
    if product == ProductKind::Service {
        let Some(kind) = service.and_then(|id| registry.service_type.get(id)) else {
            return Money::ZERO;
        };
        let disk = size.disk_gb();
        let cents = kind.spec.base_cents + per(disk, 100, kind.spec.per_100gb_cents);
        return Money::from_cents(cents);
    }
    let Some((_, market)) = registry
        .market
        .iter()
        .find(|(_, m)| m.spec.product == product)
    else {
        return Money::ZERO;
    };
    let m = &market.spec;
    let mut cents = m.base_cents
        + per(size.port_mbps, 100, m.port_100mbps_cents)
        + per(size.traffic_gb, 1000, m.traffic_tb_cents)
        + per(size.commit_mbps, 100, m.commit_100mbps_cents);
    if product == ProductKind::Colo {
        cents += per(units_of(size), 1, m.unit_cents) + per(size.watts, 100, m.watts_100_cents);
    } else {
        cents += per(size.cores, 1, m.core_cents)
            + per(size.memory_gb, 1, m.memory_gb_cents)
            + per(size.nvme_gb, 100, m.nvme_100gb_cents)
            + per(size.ssd_gb, 100, m.ssd_100gb_cents)
            + per(size.hdd_gb, 100, m.hdd_100gb_cents)
            + per(size.ai_score, 100, m.ai_100_cents);
    }
    Money::from_cents(cents)
}

/// What the market thinks a plan is worth a month.
pub fn going_rate(registry: &Registry, terms: &PlanTerms) -> Money {
    rate_of(registry, terms.product, terms.service.as_ref(), &terms.size)
}

/// What a flat megabit a second moves in a thirty day month, in gigabytes.
pub const GB_PER_MBPS: u32 = 324;

/// The committed rate that suits someone who thinks in terms of this much
/// traffic a month, in megabits a second. Real traffic comes and goes, so its
/// 95th percentile is about twice its average.
pub fn commit_for(traffic_gb: u32) -> u32 {
    (traffic_gb.div_ceil(GB_PER_MBPS / 2)).next_multiple_of(10)
}

/// A plan as it would be sold to someone who needs a certain size: cut down if
/// they need less and the plan allows it, with paid upgrades where they need
/// more. Nothing if the plan cannot be made to do.
pub fn fit(registry: &Registry, plan: &PlanTerms, need: &Sizing) -> Option<PlanTerms> {
    let colo = plan.product == ProductKind::Colo;
    let have = plan.size;
    if need.port_mbps > have.port_mbps {
        return None;
    }
    let burstable = have.commit_mbps > 0;
    let unmetered = have.traffic_gb == 0 && !burstable;
    // Someone who wants to burst will not take an allowance that runs out.
    if need.commit_mbps > 0 && !burstable && !unmetered {
        return None;
    }
    // The committed rate that does for what they want.
    let commit = if need.commit_mbps > 0 {
        need.commit_mbps
    } else if need.traffic_gb > 0 {
        commit_for(need.traffic_gb)
    } else {
        have.commit_mbps
    };
    if colo {
        let space = if need.cage_racks > 0 {
            have.cage_racks >= need.cage_racks
        } else {
            have.cage_racks == 0 && (have.units >= need.units)
        };
        if !space {
            return None;
        }
    }
    let mut sold = plan.clone();
    let mut price = plan.price.cents();
    let disk = need.disk_gb();
    if plan.sell_smaller {
        let size = &mut sold.size;
        // Nothing is cut away altogether: what is not asked for stays.
        let cut = |have: u32, need: u32| if need == 0 { have } else { have.min(need) };
        if colo {
            size.watts = cut(have.watts, need.watts);
            if need.cage_racks == 0 && need.units > 0 {
                size.units = have.units.min(need.units);
            }
        } else {
            size.cores = cut(have.cores, need.cores);
            size.memory_gb = cut(have.memory_gb, need.memory_gb);
            size.ai_score = cut(have.ai_score, need.ai_score);
            if disk > 0 {
                // Faster space will do for slower, but not the reverse.
                let others = have.ssd_gb.saturating_add(have.hdd_gb);
                let fastest = need.nvme_gb.max(disk.saturating_sub(others));
                size.nvme_gb = have.nvme_gb.min(fastest);
                let solid = need
                    .solid_gb()
                    .saturating_sub(size.nvme_gb)
                    .max(disk.saturating_sub(size.nvme_gb.saturating_add(have.hdd_gb)));
                size.ssd_gb = have.ssd_gb.min(solid);
                size.hdd_gb = have.hdd_gb.min(disk.saturating_sub(size.solid_gb()));
            }
        }
        if have.traffic_gb > 0 {
            size.traffic_gb = cut(have.traffic_gb, need.traffic_gb);
        }
        if burstable {
            size.commit_mbps = cut(have.commit_mbps, commit);
        }
        if sold.size != have {
            let product = plan.product;
            let service = plan.service.as_ref();
            let full = rate_of(registry, product, service, &have).cents().max(1);
            let part = rate_of(registry, product, service, &sold.size).cents();
            price = price.saturating_mul(part.min(full)) / full;
        }
    }
    let offered = plan.upgrades;
    let size = &mut sold.size;
    let mut more = |have: &mut u32, need: u32, step: u32, cents: i64| {
        let short = need.saturating_sub(*have);
        if short == 0 {
            return Some(());
        }
        if cents == 0 {
            return None;
        }
        let steps = short.div_ceil(step);
        *have = have.saturating_add(steps.saturating_mul(step));
        price = price.saturating_add(cents.saturating_mul(i64::from(steps)));
        Some(())
    };
    if colo {
        more(&mut size.watts, need.watts, 100, offered.watts_100_cents)?;
    } else {
        more(&mut size.cores, need.cores, 1, offered.core_cents)?;
        more(&mut size.ai_score, need.ai_score, 100, offered.ai_100_cents)?;
        more(
            &mut size.memory_gb,
            need.memory_gb,
            1,
            offered.memory_gb_cents,
        )?;
        more(
            &mut size.nvme_gb,
            need.nvme_gb,
            100,
            offered.nvme_100gb_cents,
        )?;
        let wanting = need.solid_gb().saturating_sub(size.solid_gb());
        if wanting > 0 {
            let want = size.ssd_gb.saturating_add(wanting);
            more(&mut size.ssd_gb, want, 100, offered.ssd_100gb_cents)?;
        }
        let short = disk.saturating_sub(size.disk_gb());
        if short > 0 {
            if offered.hdd_100gb_cents > 0 {
                let want = size.hdd_gb + short;
                more(&mut size.hdd_gb, want, 100, offered.hdd_100gb_cents)?;
            } else {
                let want = size.ssd_gb + short;
                more(&mut size.ssd_gb, want, 100, offered.ssd_100gb_cents)?;
            }
        }
    }
    if size.traffic_gb > 0 {
        let cents = offered.traffic_tb_cents;
        more(&mut size.traffic_gb, need.traffic_gb, 1000, cents)?;
    }
    if burstable {
        let cents = offered.commit_100mbps_cents;
        more(&mut size.commit_mbps, commit, 100, cents)?;
        // The port has to carry what is committed.
        if size.commit_mbps > size.port_mbps {
            return None;
        }
    }
    sold.price = Money::from_cents(price);
    Some(sold)
}

impl Business {
    pub fn plans(&self) -> &[Plan] {
        &self.plans
    }

    pub fn plan(&self, number: u32) -> Option<&Plan> {
        self.plans.iter().find(|p| p.number == number)
    }

    /// Clients who have a plan or are waiting for it.
    pub fn subscribers(&self, plan: u32) -> usize {
        self.clients.values().filter(|c| c.plan == plan).count()
    }

    fn check_terms(&self, registry: &Registry, terms: &PlanTerms) -> Result<(), E> {
        if !valid_name(&terms.name) {
            return Err(E::InvalidName);
        }
        let size = &terms.size;
        let money = [
            terms.price,
            terms.setup,
            terms.overage_tb,
            terms.overage_mbps,
            terms.overage_kwh,
        ];
        let u = terms.upgrades;
        let upgrades = [
            u.commit_100mbps_cents,
            u.core_cents,
            u.memory_gb_cents,
            u.nvme_100gb_cents,
            u.ssd_100gb_cents,
            u.hdd_100gb_cents,
            u.traffic_tb_cents,
            u.watts_100_cents,
            u.ai_100_cents,
        ];
        let prices = money
            .into_iter()
            .chain(upgrades.into_iter().map(Money::from_cents))
            .chain(terms.addons.iter().map(|a| a.price));
        if prices
            .into_iter()
            .any(|p| p < Money::ZERO || p > Money::from_units(MAX_PRICE))
        {
            return Err(E::BadPlan);
        }
        let sized = match terms.product {
            ProductKind::Dedicated | ProductKind::Vps => {
                size.cores > 0 && size.memory_gb > 0 && size.disk_gb() > 0
            }
            ProductKind::Service => size.disk_gb() > 0,
            ProductKind::Colo => size.watts > 0 && (size.units > 0) != (size.cage_racks > 0),
        };
        let within = size.cores <= 1024
            && size.memory_gb <= 1 << 16
            && size.nvme_gb <= 1 << 22
            && size.ssd_gb <= 1 << 22
            && size.hdd_gb <= 1 << 22
            && size.port_mbps <= 1_000_000
            && size.traffic_gb <= 1 << 24
            && size.units <= 48
            && size.cage_racks <= 8
            && size.watts <= 1_000_000
            && size.ai_score <= 1_000_000
            && (size.ai_score == 0 || terms.product == ProductKind::Dedicated)
            && (size.commit_mbps == 0
                || (size.traffic_gb == 0 && size.commit_mbps <= size.port_mbps));
        let promo_ok = terms.promo.is_none_or(|p| {
            (1..=MAX_DISCOUNT).contains(&p.percent)
                && (1..=12).contains(&p.months)
                && p.days_left <= MAX_PROMO_DAYS
        });
        if !sized
            || !within
            || !promo_ok
            || terms.quarterly_discount > MAX_DISCOUNT
            || terms.annual_discount > MAX_DISCOUNT
        {
            return Err(E::BadPlan);
        }
        let service = terms.service.as_ref().map(|s| registry.service_type.get(s));
        match (terms.product, service) {
            (ProductKind::Service, Some(Some(_))) => {}
            (ProductKind::Service, _) | (_, Some(_)) => return Err(E::BadPlan),
            _ => {}
        }
        for (i, offer) in terms.addons.iter().enumerate() {
            let addon = registry.addon.get(&offer.addon).ok_or(E::UnknownItem)?;
            let twice = terms.addons[..i].iter().any(|a| a.addon == offer.addon);
            if twice || !addon.spec.products.contains(&terms.product) {
                return Err(E::BadPlan);
            }
        }
        match terms.pool {
            Some(pool) => {
                let pool = self.pool(pool).ok_or(E::UnknownPool)?;
                if self.role_for(registry, terms)
                    != registry.os.get(&pool.system).map(|o| o.spec.role)
                {
                    return Err(E::WrongPool);
                }
            }
            None if terms.product != ProductKind::Colo => return Err(E::NeedsPool),
            None => {}
        }
        Ok(())
    }

    /// Saves a new plan, or changes one. With `keep_old_prices`, those who have
    /// it already go on paying what they did. Otherwise a new price reaches
    /// them when their term next renews. What they were sold does not change.
    pub(crate) fn save_plan(
        &mut self,
        registry: &Registry,
        number: Option<u32>,
        terms: &PlanTerms,
        keep_old_prices: bool,
    ) -> Result<(), E> {
        self.check_terms(registry, terms)?;
        match number {
            None => {
                if self.plans.len() >= MAX_PLANS {
                    return Err(E::TooMuchAtOnce);
                }
                let number = self.next_number();
                self.plans.push(Plan {
                    number,
                    terms: terms.clone(),
                });
            }
            Some(number) => {
                let sold = self.subscribers(number) > 0;
                let plan = self.plans.iter_mut().find(|p| p.number == number);
                let plan = plan.ok_or(E::UnknownPlan)?;
                let other =
                    plan.terms.product != terms.product || plan.terms.service != terms.service;
                if sold && other {
                    return Err(E::PlanInUse);
                }
                plan.terms = terms.clone();
                for client in self.clients.values_mut().filter(|c| c.plan == number) {
                    client.reprice(registry, terms, keep_old_prices);
                }
            }
        }
        Ok(())
    }

    /// Takes a plan away. It must have no clients.
    pub(crate) fn delete_plan(&mut self, number: u32) -> Result<(), E> {
        if self.subscribers(number) > 0 {
            return Err(E::PlanInUse);
        }
        let before = self.plans.len();
        self.plans.retain(|p| p.number != number);
        if self.plans.len() == before {
            return Err(E::UnknownPlan);
        }
        Ok(())
    }

    /// Runs promotions down by a day.
    pub(super) fn age_plans(&mut self) {
        for plan in &mut self.plans {
            if let Some(promo) = &mut plan.terms.promo {
                promo.days_left = promo.days_left.saturating_sub(1);
                if promo.days_left == 0 {
                    plan.terms.promo = None;
                }
            }
        }
    }
}
