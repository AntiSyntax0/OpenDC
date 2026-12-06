//! Shoppers: who comes looking, what they compare and whether they buy.

use opendc_data::defs::{ProductKind, Segment, Sizing, StaffJob, Want};
use opendc_data::{Id, Registry};
use serde::{Deserialize, Serialize};

use super::clients::Signing;
use super::{Business, Ground, LEVEL_POINTS, PlanTerms, fit, going_rate, rate_of};
use crate::Money;
use crate::plant::Plant;

/// Kinds of shopper turned away that are remembered.
const UNMET_KEPT: usize = 12;
/// Chances are in parts of a million.
const MILLION: u64 = 1_000_000;

/// Why a shopper went elsewhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Lost {
    /// No plan on sale had what they were after.
    NoPlan,
    /// What would have done was too expensive.
    Price,
    /// The plan they wanted had reached its limit.
    SoldOut,
    /// There was no room for them.
    NoRoom,
    /// There was a machine for them, and none with a management controller
    /// they could reach.
    NoManagement,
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
    const CURVE: [(i64, i64); 6] = [
        (60, 98),
        (80, 90),
        (100, 72),
        (120, 40),
        (140, 12),
        (160, 0),
    ];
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
/// Most of it comes with the first level; the levels after add a little.
fn pull(reputation: u32) -> u64 {
    let first = reputation.min(LEVEL_POINTS);
    let later = (reputation - first).min(4 * LEVEL_POINTS);
    70 + u64::from(first) * 3 / 10 + u64::from(later) / 20
}

/// Whether a plan has everything a shopper needs.
pub(super) fn covers(plan: &PlanTerms, need: &Sizing) -> bool {
    let have = &plan.size;
    let unmetered = have.traffic_gb == 0 && have.commit_mbps == 0;
    let traffic = unmetered
        || if need.commit_mbps > 0 {
            have.commit_mbps >= need.commit_mbps
        } else if have.commit_mbps > 0 {
            have.commit_mbps >= super::commit_for(need.traffic_gb)
        } else {
            have.traffic_gb >= need.traffic_gb
        };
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
        && have.ai_score >= need.ai_score
        && have.memory_gb >= need.memory_gb
        // Faster space will do for slower, but not the reverse.
        && have.nvme_gb >= need.nvme_gb
        && have.solid_gb() >= need.solid_gb()
        && have.disk_gb() >= need.disk_gb()
}

struct Shopper {
    segment: Id,
    product: ProductKind,
    service: Option<Id>,
    need: Sizing,
    addons: Vec<Id>,
    months: u8,
    /// Whether they insist on a management controller.
    management: bool,
}

struct Offer {
    /// How the price strikes them, in percent of what it is worth to them.
    strikes: i64,
    plan: u32,
    /// The plan as they would have it.
    terms: PlanTerms,
    /// The add-ons they would take.
    addons: Vec<Id>,
    /// Whether they wanted backups that there is no room to keep.
    no_backup: bool,
}

impl Business {
    /// Shoppers this month who went elsewhere, by reason.
    pub fn lost(&self) -> impl Iterator<Item = (Lost, u32)> {
        self.lost.iter().map(|(&why, &n)| (why, n))
    }

    /// Shoppers this month who bought without the backups they wanted, as
    /// there was no room to keep them.
    pub fn without_backups(&self) -> u32 {
        self.no_backup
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
        let unlocked = self.unlock_reputation();
        let selling = u64::from(100 + self.staff_power(ground.registry, StaffJob::Sales))
            * self.rival_leads(ground.registry)
            / 100;
        let mut coming = Vec::new();
        for (id, entry) in &ground.registry.segment {
            let segment = &entry.spec;
            if unlocked < segment.min_reputation {
                continue;
            }
            // Some kinds of client come only once the lab has opened them.
            if segment
                .research
                .as_ref()
                .is_some_and(|r| !self.researched(r))
            {
                continue;
            }
            for want in &segment.wants {
                // A month is thirty days here.
                let chance = u64::from(want.leads_milli) * 1000 * pull(reputation) / 100 / 720;
                let chance = chance * selling / 100;
                let budget = self.ad_budget(id);
                let chance = chance * (100 + super::ads::extra_percent(budget)) / 100;
                let chance = chance * u64::from(self.leads_percent) / 100;
                let mut count = chance / MILLION;
                if u64::from(ground.rng.below(MILLION as u32)) < chance % MILLION {
                    count += 1;
                }
                for _ in 0..count {
                    let mut one = shopper(ground, id, segment, want);
                    // A big budget draws the occasional large client.
                    if budget >= super::ads::BIG_BUDGET && ground.rng.below(4) == 0 {
                        one.need = *want.sizes.last().unwrap_or(&one.need);
                    }
                    coming.push(one);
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
        plant: &Plant,
        segment: &Segment,
        shopper: &Shopper,
        plan: &super::Plan,
    ) -> Option<Offer> {
        let terms = &plan.terms;
        if !terms.on_sale || terms.product != shopper.product || terms.service != shopper.service {
            return None;
        }
        let sold = fit(registry, terms, &shopper.need)?;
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
        // Some want their own kind of system under them.
        if !segment.systems.is_empty() && terms.product != ProductKind::Colo {
            let system = terms.pool.and_then(|p| self.pool(p)).map(|p| &p.system);
            if !system.is_some_and(|s| segment.systems.contains(s)) {
                return None;
            }
        }
        // And some will not do without certain add-ons.
        if segment
            .requires_addons
            .iter()
            .any(|a| terms.addon(a).is_none())
        {
            return None;
        }
        let mut price = sold.price.cents();
        let mut worth = {
            // What they need is worth full price to them, and extras half.
            let need = rate_of(
                registry,
                terms.product,
                terms.service.as_ref(),
                &shopper.need,
            );
            let have = going_rate(registry, &sold);
            let base = need.cents() + (have.cents() - need.cents()).max(0) / 2;
            // Demanding clients pay for what they demand.
            let base = base * i64::from(segment.pay_percent) / 100;
            self.market_worth(Money::from_cents(base)).cents()
        };
        let mut missing = 0;
        let mut taken = Vec::new();
        let mut no_backup = false;
        for wanted in &shopper.addons {
            let Some(addon) = registry.addon.get(wanted) else {
                continue;
            };
            let addon_worth = self.market_worth(Money::from_cents(addon.spec.market_cents));
            // Backups are only on offer while there is somewhere to put them.
            let disk = sold.size.disk_gb();
            let gb = disk.saturating_mul(addon.spec.backup_percent.into()) / 100;
            let room = gb == 0 || self.room_for_backup(registry, plant, gb, terms.pool);
            match terms.addon(wanted) {
                Some(offer) if room => {
                    price += offer.price.cents();
                    worth += addon_worth.cents();
                    taken.push(wanted.clone());
                }
                offer if addon.spec.products.contains(&terms.product) => {
                    no_backup |= offer.is_some();
                    missing += 1;
                }
                _ => {}
            }
        }
        if segment.requires_addons.iter().any(|a| !taken.contains(a)) {
            return None;
        }
        price = price * (100 - i64::from(terms.discount(shopper.months))) / 100;
        if let Some(promo) = terms.promo {
            let share = i64::from(promo.percent) * i64::from(promo.months.min(12));
            price = price * (1200 - share) / 1200;
        }
        let ratio = price.saturating_mul(100) / worth.max(1);
        let strikes = 100 + (ratio - 100) * i64::from(segment.price_percent) / 100 + missing * 6;
        Some(Offer {
            strikes,
            plan: plan.number,
            terms: sold,
            addons: taken,
            no_backup,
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
            .filter_map(|p| self.weigh(registry, ground.plant, segment, shopper, p))
            .collect();
        if offers.is_empty() {
            self.turn_away(shopper, Lost::NoPlan);
            return;
        }
        offers.sort_by_key(|o| (o.strikes, o.plan));
        // A little known firm is taken a chance on less often.
        let trust = (85 + self.reputation().min(LEVEL_POINTS) / 10).min(100);
        let tour = if segment.tours {
            self.tour_points(registry, (ground.plant, ground.campus), ground.now)
        } else {
            0
        };
        let chance = (buy_chance(offers[0].strikes) * trust / 100 + tour).min(100);
        let roll = ground.rng.below(100);
        if roll >= chance {
            if offers[0].strikes > 110 {
                self.turn_away(shopper, Lost::Price);
            }
            return;
        }
        let mut why = Lost::NoRoom;
        let firewall = self.requires_firewall(segment.firewall_percent);
        for offer in offers {
            // Nobody settles for something they would not have chosen.
            if roll >= (buy_chance(offer.strikes) * trust / 100 + tour).min(100) {
                break;
            }
            let mut terms = offer.terms;
            terms.needs_management = shopper.management;
            terms.needs_firewall = firewall;
            if terms.limit > 0 && self.subscribers(offer.plan) >= usize::from(terms.limit) {
                why = Lost::SoldOut;
                continue;
            }
            // Whether there would be a machine for one who asked less.
            let mut plain = terms.clone();
            plain.needs_management = false;
            let unmanaged = shopper.management
                && self
                    .lodging(registry, ground.plant, &plain, &offer.addons)
                    .is_some();
            let signing = Signing {
                segment: shopper.segment.clone(),
                plan: offer.plan,
                terms,
                need: shopper.need,
                addons: offer.addons,
                months: shopper.months,
            };
            if self.sign(ground, signing) {
                self.no_backup += u32::from(offer.no_backup);
                return;
            }
            if unmanaged {
                why = Lost::NoManagement;
            }
        }
        self.turn_away(shopper, why);
    }

    /// Signs a client of a kind to a plan, as a way of beginning has them,
    /// in the smallest size of theirs the plan holds. Returns their number,
    /// or nothing if the plan will not do for them or there is no room.
    pub(crate) fn sign_at_start(
        &mut self,
        ground: &mut Ground<'_>,
        segment_id: &Id,
        plan: u32,
    ) -> Option<u32> {
        let registry = ground.registry;
        let segment = &registry.segment.get(segment_id)?.spec;
        let found = self.plans.iter().find(|p| p.number == plan)?.clone();
        let terms = &found.terms;
        let want = segment
            .wants
            .iter()
            .find(|w| w.product == terms.product && w.service == terms.service)?;
        let mut one = shopper(ground, segment_id, segment, want);
        one.management = false;
        one.need = *want
            .sizes
            .iter()
            .find(|need| fit(registry, terms, need).is_some())?;
        let offer = self.weigh(registry, ground.plant, segment, &one, &found)?;
        let signing = Signing {
            segment: one.segment,
            plan: offer.plan,
            terms: offer.terms,
            need: one.need,
            addons: offer.addons,
            months: one.months,
        };
        if !self.sign(ground, signing) {
            return None;
        }
        let number = self.numbered;
        if self.client(number)?.state == super::ClientState::Requested {
            self.answer_request(ground, number, true).ok()?;
        }
        Some(number)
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
    let mut addons: Vec<Id> = segment
        .addons
        .iter()
        .filter(|wish| rng.below(100) < u32::from(wish.percent))
        .map(|wish| wish.addon.clone())
        .collect();
    for addon in &segment.requires_addons {
        if !addons.contains(addon) {
            addons.push(addon.clone());
        }
    }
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
    let management = want.product == ProductKind::Dedicated
        && want.management_percent > 0
        && rng.below(100) < u32::from(want.management_percent);
    Shopper {
        management,
        segment: id.clone(),
        product: want.product,
        service: want.service.clone(),
        need,
        addons,
        months,
    }
}
