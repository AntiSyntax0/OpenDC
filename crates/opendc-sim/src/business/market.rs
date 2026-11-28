//! Shoppers: who comes looking, what they compare and whether they buy.

use opendc_data::defs::{ProductKind, Segment, Sizing, Want};
use opendc_data::{Id, Registry};
use serde::{Deserialize, Serialize};

use super::clients::Signing;
use super::{Business, Ground, PlanTerms, going_rate, rate_of};
use crate::Money;

/// Kinds of shopper turned away that are remembered.
const UNMET_KEPT: usize = 12;
/// Chances are in parts of a million.
const MILLION: u64 = 1_000_000;

/// Why a shopper went elsewhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Lost {
    /// No plan on sale had what they were after.
    NoPlan,
    /// What would have done was too dear.
    Price,
    /// The plan they wanted had reached its limit.
    SoldOut,
    /// There was no room for them.
    NoRoom,
}

/// What a shopper was after and could not get.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unmet {
    pub segment: Id,
    pub product: ProductKind,
    pub service: Option<Id>,
    pub size: Sizing,
    pub why: Lost,
}

/// The chance in percent that a shopper buys, from how the price strikes them
/// as a percentage of what the thing is worth to them.
pub fn buy_chance(price_percent: i64) -> u32 {
    const CURVE: [(i64, i64); 6] = [(60, 95), (80, 80), (100, 55), (120, 25), (140, 8), (160, 0)];
    let mut before = CURVE[0];
    if price_percent <= before.0 {
        return before.1 as u32;
    }
    for point in CURVE {
        if price_percent <= point.0 {
            let along = (price_percent - before.0) * (point.1 - before.1);
            return (before.1 + along / (point.0 - before.0).max(1)) as u32;
        }
        before = point;
    }
    0
}

/// How many more or fewer shoppers a name brings, in percent.
fn pull(reputation: u32) -> u64 {
    40 + u64::from(reputation) * 3 / 10
}

/// Whether a plan has everything a shopper needs.
pub(super) fn covers(plan: &PlanTerms, need: &Sizing) -> bool {
    let have = &plan.size;
    let traffic = have.traffic_gb == 0 || have.traffic_gb >= need.traffic_gb;
    let port = have.port_mbps >= need.port_mbps;
    if !traffic || !port {
        return false;
    }
    if plan.product == ProductKind::Colo {
        let space = if need.cage_racks > 0 {
            have.cage_racks >= need.cage_racks
        } else {
            have.cage_racks == 0 && have.units >= need.units
        };
        return space && have.watts >= need.watts;
    }
    have.cores >= need.cores
        && have.memory_gb >= need.memory_gb
        // Solid state space will do for spinning disk, but not the reverse.
        && have.ssd_gb >= need.ssd_gb
        && u64::from(have.ssd_gb) + u64::from(have.hdd_gb)
            >= u64::from(need.ssd_gb) + u64::from(need.hdd_gb)
}

struct Shopper {
    segment: Id,
    product: ProductKind,
    service: Option<Id>,
    need: Sizing,
    addons: Vec<Id>,
    months: u8,
}

struct Offer {
    /// How the price strikes them, in percent of what it is worth to them.
    strikes: i64,
    plan: u32,
}

impl Business {
    /// Shoppers this month who went elsewhere, by reason.
    pub fn lost(&self) -> impl Iterator<Item = (Lost, u32)> {
        self.lost.iter().map(|(&why, &n)| (why, n))
    }

    /// The latest shoppers who could not get what they wanted, newest last.
    pub fn unmet(&self) -> impl DoubleEndedIterator<Item = &Unmet> {
        self.unmet.iter()
    }

    fn turn_away(&mut self, shopper: &Shopper, why: Lost) {
        *self.lost.entry(why).or_default() += 1;
        if why == Lost::Price {
            return;
        }
        let unmet = Unmet {
            segment: shopper.segment.clone(),
            product: shopper.product,
            service: shopper.service.clone(),
            size: shopper.need,
            why,
        };
        self.unmet.retain(|u| *u != unmet);
        if self.unmet.len() == UNMET_KEPT {
            self.unmet.pop_front();
        }
        self.unmet.push_back(unmet);
    }

    /// An hour's worth of shoppers.
    pub(super) fn shoppers(&mut self, ground: &mut Ground<'_>) {
        // Nobody can reach a company that has been cut off.
        if ground.campus.suspended() {
            return;
        }
        let reputation = self.reputation();
        let mut coming = Vec::new();
        for (id, entry) in &ground.registry.segment {
            let segment = &entry.spec;
            if reputation < segment.min_reputation {
                continue;
            }
            for want in &segment.wants {
                // A month is thirty days here.
                let chance = u64::from(want.leads_milli) * 1000 * pull(reputation) / 100 / 720;
                let mut count = chance / MILLION;
                if u64::from(ground.rng.below(MILLION as u32)) < chance % MILLION {
                    count += 1;
                }
                for _ in 0..count {
                    coming.push(shopper(ground, id, segment, want));
                }
            }
        }
        for shopper in coming {
            self.serve(ground, &shopper);
        }
    }

    /// How a plan strikes a shopper, or nothing if it will not do at all.
    fn weigh(
        &self,
        registry: &Registry,
        segment: &Segment,
        shopper: &Shopper,
        plan: &super::Plan,
    ) -> Option<Offer> {
        let terms = &plan.terms;
        if !terms.on_sale
            || terms.product != shopper.product
            || terms.service != shopper.service
            || !covers(terms, &shopper.need)
        {
            return None;
        }
        if segment.supported_os && terms.product != ProductKind::Colo {
            let supported = terms
                .pool
                .and_then(|p| self.pool(p))
                .and_then(|p| registry.os.get(&p.system))
                .is_some_and(|o| o.spec.supported);
            if !supported {
                return None;
            }
        }
        let mut price = terms.price.cents();
        let mut worth = {
            // What they need is worth full price to them, and extras half.
            let need = rate_of(
                registry,
                terms.product,
                terms.service.as_ref(),
                &shopper.need,
            );
            let have = going_rate(registry, terms);
            need.cents() + (have.cents() - need.cents()).max(0) / 2
        };
        let mut missing = 0;
        for wanted in &shopper.addons {
            match (terms.addon(wanted), registry.addon.get(wanted)) {
                (Some(offer), Some(addon)) => {
                    price += offer.price.cents();
                    worth += addon.spec.market_cents;
                }
                (None, Some(addon)) if addon.spec.products.contains(&terms.product) => {
                    missing += 1;
                }
                _ => {}
            }
        }
        price = price * (100 - i64::from(terms.discount(shopper.months))) / 100;
        if let Some(promo) = terms.promo {
            let share = i64::from(promo.percent) * i64::from(promo.months.min(12));
            price = price * (1200 - share) / 1200;
        }
        let ratio = price.saturating_mul(100) / worth.max(1);
        let strikes = 100 + (ratio - 100) * i64::from(segment.price_percent) / 100 + missing * 10;
        Some(Offer {
            strikes,
            plan: plan.number,
        })
    }

    fn serve(&mut self, ground: &mut Ground<'_>, shopper: &Shopper) {
        let registry = ground.registry;
        let Some(entry) = registry.segment.get(&shopper.segment) else {
            return;
        };
        let segment = &entry.spec;
        let mut offers: Vec<Offer> = self
            .plans
            .iter()
            .filter_map(|p| self.weigh(registry, segment, shopper, p))
            .collect();
        if offers.is_empty() {
            self.turn_away(shopper, Lost::NoPlan);
            return;
        }
        offers.sort_by_key(|o| (o.strikes, o.plan));
        // A little known firm is taken a chance on less often.
        let trust = (70 + self.reputation() / 10).min(100);
        let chance = buy_chance(offers[0].strikes) * trust / 100;
        let roll = ground.rng.below(100);
        if roll >= chance {
            if offers[0].strikes > 110 {
                self.turn_away(shopper, Lost::Price);
            }
            return;
        }
        let mut why = Lost::NoRoom;
        for offer in offers {
            // Nobody settles for something they would not have chosen.
            if roll >= buy_chance(offer.strikes) * trust / 100 {
                break;
            }
            let Some(plan) = self.plan(offer.plan) else {
                continue;
            };
            let terms = plan.terms.clone();
            if terms.limit > 0 && self.subscribers(offer.plan) >= usize::from(terms.limit) {
                why = Lost::SoldOut;
                continue;
            }
            let addons: Vec<Id> = shopper
                .addons
                .iter()
                .filter(|a| terms.addon(a).is_some())
                .cloned()
                .collect();
            let signing = Signing {
                segment: shopper.segment.clone(),
                plan: offer.plan,
                terms,
                need: shopper.need,
                addons,
                months: shopper.months,
            };
            if self.sign(ground, signing) {
                return;
            }
        }
        self.turn_away(shopper, why);
    }

    /// What a client pays a month for add-ons, at the going rate, to judge
    /// their price by.
    pub(super) fn addon_worth(registry: &Registry, addons: &[super::PlanAddon]) -> Money {
        addons
            .iter()
            .filter_map(|a| registry.addon.get(&a.addon))
            .fold(Money::ZERO, |sum, a| {
                sum.plus(Money::from_cents(a.spec.market_cents))
            })
    }
}

fn shopper(ground: &mut Ground<'_>, id: &Id, segment: &Segment, want: &Want) -> Shopper {
    let rng = &mut *ground.rng;
    let need = want.sizes[rng.below(want.sizes.len() as u32) as usize];
    let addons = segment
        .addons
        .iter()
        .filter(|wish| rng.below(100) < u32::from(wish.percent))
        .map(|wish| wish.addon.clone())
        .collect();
    let weights = segment.term_weights.map(u32::from);
    let mut pick = rng.below(weights.iter().sum::<u32>().max(1));
    let mut months = 1;
    for (weight, term) in weights.into_iter().zip([1, 3, 12]) {
        if pick < weight {
            months = term;
            break;
        }
        pick -= weight;
    }
    Shopper {
        segment: id.clone(),
        product: want.product,
        service: want.service.clone(),
        need,
        addons,
        months,
    }
}
