//! The plans on sale and their price books.

use opendc_data::Id;
use opendc_data::defs::{ProductKind, Sizing, Upgrades};
use opendc_sim::business::{
    GB_PER_MBPS, PlanAddon, PlanTerms, Promo, going_rate, rate_of, terms_from_template,
};
use opendc_sim::{Command, MAX_NAME_CHARS, Money};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::{BUTTON, TALL_ROW, command_button, words};
use crate::catalog::{bandwidth, money, parse_money, quantity};
use crate::hud::column::Column;
use crate::hud::finder;
use crate::hud::servers::{row_colors, tall_row};
use crate::hud::trouble::has_router;
use crate::hud::words::{fill, name_of};
use crate::hud::{Action, Hud, World};
use crate::strings::Strings;

const LIST: i32 = 164;
const SIDE: i32 = 156;
const ROW: i32 = 14;
const PLANS: WidgetId = WidgetId("business.plans", 0);
const TEMPLATES: WidgetId = WidgetId("business.templates", 0);
const FIELDS: WidgetId = WidgetId("business.fields", 0);

const CORES: &[u32] = &[1, 2, 4, 6, 8, 12, 16, 24, 32, 48, 64, 96, 128];
const MEMORY: &[u32] = &[
    1, 2, 4, 8, 16, 32, 64, 96, 128, 192, 256, 384, 512, 768, 1024,
];
const SSD: &[u32] = &[
    0, 10, 25, 50, 80, 100, 160, 250, 500, 1000, 2000, 4000, 8000,
];
const HDD: &[u32] = &[
    0, 100, 250, 500, 1000, 2000, 4000, 8000, 16000, 32000, 64000,
];
const AI: &[u32] = &[
    0, 100, 250, 500, 1000, 2000, 3000, 4000, 6000, 8000, 12_000, 16_000,
];
const PORTS: &[u32] = &[100, 1000, 2500, 10_000, 25_000, 40_000, 100_000];
const TRAFFIC: &[u32] = &[
    0, 500, 1000, 2000, 3000, 5000, 10_000, 20_000, 50_000, 100_000,
];
const COMMITS: &[u32] = &[0, 10, 20, 50, 100, 200, 500, 1000, 2000, 5000, 10_000];
const UNITS: &[u32] = &[1, 2, 4, 10, 21, 42];
const CAGES: &[u32] = &[0, 1, 2, 3, 4, 6, 8];
const WATTS: &[u32] = &[
    100, 200, 300, 500, 750, 1000, 2000, 3000, 5000, 7500, 10_000, 15_000, 20_000, 30_000,
];
const LIMITS: &[u32] = &[0, 1, 2, 3, 5, 10, 25, 50, 100, 200, 500];
const DISCOUNTS: &[u32] = &[0, 2, 5, 8, 10, 12, 15, 20, 25, 30, 40, 50];
const PROMOS: &[u32] = &[0, 10, 15, 20, 25, 30, 40, 50, 75];
const PROMO_MONTHS: &[u32] = &[1, 2, 3, 6, 12];
const PROMO_DAYS: &[u32] = &[7, 14, 30, 60, 90, 180, 365];

/// The most characters a typed price can have.
const MOST_PRICE: usize = 14;

/// A price that is being typed.
struct Typing {
    field: Field,
    text: String,
    /// The terms as they were when the box was taken up, which come back if
    /// what is typed is no price.
    before: PlanTerms,
}

/// The plan being worked on: a copy that is saved when the player says so.
struct Draft {
    number: u32,
    terms: PlanTerms,
    /// The plan as it was when the copy was taken.
    was: PlanTerms,
}

#[derive(Default)]
pub struct PlansState {
    draft: Option<Draft>,
    typing: Option<Typing>,
    /// Whether the ready-made plans are shown, to make a new one.
    pub(super) adding: bool,
    template: usize,
    keep_old_prices: bool,
    /// The plan to open when the next pass finds it.
    wanted: Option<u32>,
    /// A plan that was just asked for.
    expected: Option<PlanTerms>,
}

impl PlansState {
    #[cfg(test)]
    pub fn drafted_price(&self) -> Option<Money> {
        self.draft.as_ref().map(|d| d.terms.price)
    }

    pub fn open(&mut self, number: u32) {
        self.wanted = Some(number);
        self.adding = false;
    }

    pub fn expect(&mut self, terms: &PlanTerms) {
        self.expected = Some(terms.clone());
        self.adding = false;
    }
}

/// The next value up or down a ladder of values.
fn step(ladder: &[u32], value: u32, up: bool) -> u32 {
    let next = if up {
        ladder.iter().copied().find(|&v| v > value)
    } else {
        ladder.iter().copied().rev().find(|&v| v < value)
    };
    next.unwrap_or(value)
}

/// How far one press moves a price, which grows with the price.
fn price_step(price: Money) -> i64 {
    match price.cents() {
        ..2_000 => 100,
        2_000..10_000 => 200,
        10_000..50_000 => 1_000,
        50_000..200_000 => 2_500,
        _ => 10_000,
    }
}

fn moved(price: Money, by: i64, up: bool) -> Money {
    let by = if up { by } else { -by };
    let cents = price.cents().saturating_add(by);
    Money::from_cents(cents.max(0))
}

fn price_moved(price: Money, up: bool) -> Money {
    // Going down takes the step of the price below, so up and down meet.
    let from = if up {
        price
    } else {
        Money::from_cents(price.cents() - 1)
    };
    moved(price, price_step(from), up)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Pool,
    Cores,
    Memory,
    Nvme,
    Ssd,
    Hdd,
    /// The AI score of the cards a dedicated server carries.
    Ai,
    Units,
    Cage,
    Watts,
    Port,
    Traffic,
    Price,
    Setup,
    Commit,
    OverageTb,
    OverageMbps,
    OverageKwh,
    Quarterly,
    Annual,
    Promo,
    PromoMonths,
    PromoDays,
    Limit,
    Approval,
    OnSale,
    /// An add-on, by its place among those the product can have.
    Addon(usize),
    SellSmaller,
    /// What more of a resource costs.
    Upgrade(Extra),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Extra {
    Core,
    Memory,
    Nvme,
    Ssd,
    Hdd,
    Traffic,
    Commit,
    Watts,
    Ai,
}

impl Extra {
    fn key(self) -> &'static str {
        match self {
            Self::Core => "up_core",
            Self::Memory => "up_memory",
            Self::Nvme => "up_nvme",
            Self::Ssd => "up_ssd",
            Self::Hdd => "up_hdd",
            Self::Traffic => "up_traffic",
            Self::Commit => "up_commit",
            Self::Watts => "up_watts",
            Self::Ai => "up_ai",
        }
    }

    fn price(self, upgrades: &mut Upgrades) -> &mut i64 {
        match self {
            Self::Core => &mut upgrades.core_cents,
            Self::Memory => &mut upgrades.memory_gb_cents,
            Self::Nvme => &mut upgrades.nvme_100gb_cents,
            Self::Ssd => &mut upgrades.ssd_100gb_cents,
            Self::Hdd => &mut upgrades.hdd_100gb_cents,
            Self::Traffic => &mut upgrades.traffic_tb_cents,
            Self::Commit => &mut upgrades.commit_100mbps_cents,
            Self::Watts => &mut upgrades.watts_100_cents,
            Self::Ai => &mut upgrades.ai_100_cents,
        }
    }

    /// The going price of one step, to start from.
    fn usual(self, world: &World<'_>, terms: &PlanTerms) -> i64 {
        let mut one = Sizing::default();
        match self {
            Self::Core => one.cores = 1,
            Self::Memory => one.memory_gb = 1,
            Self::Nvme => one.nvme_gb = 100,
            Self::Ssd => one.ssd_gb = 100,
            Self::Hdd => one.hdd_gb = 100,
            Self::Traffic => one.traffic_gb = 1000,
            Self::Commit => one.commit_mbps = 100,
            Self::Watts => one.watts = 100,
            Self::Ai => one.ai_score = 100,
        }
        let rate = |size: &Sizing| {
            rate_of(world.registry, terms.product, terms.service.as_ref(), size).cents()
        };
        let step = Money::from_cents(rate(&one) - rate(&Sizing::default()));
        world.game.business().market_worth(step).cents().max(25)
    }

    /// The upgrades that mean something for a plan, by how it bills traffic.
    fn offered(terms: &PlanTerms) -> impl Iterator<Item = Self> {
        let burstable = terms.size.commit_mbps > 0;
        let metered = terms.size.traffic_gb > 0;
        Self::for_product(terms.product)
            .iter()
            .copied()
            .filter(move |&extra| match extra {
                Self::Traffic => metered,
                Self::Commit => burstable,
                _ => true,
            })
    }

    fn for_product(product: ProductKind) -> &'static [Self] {
        match product {
            ProductKind::Vps => &[
                Self::Core,
                Self::Memory,
                Self::Nvme,
                Self::Ssd,
                Self::Hdd,
                Self::Traffic,
                Self::Commit,
            ],
            // A whole server has the processors it has.
            ProductKind::Dedicated => &[
                Self::Memory,
                Self::Nvme,
                Self::Ssd,
                Self::Hdd,
                Self::Ai,
                Self::Traffic,
                Self::Commit,
            ],
            ProductKind::Service => &[Self::Nvme, Self::Ssd, Self::Hdd],
            ProductKind::Colo => &[Self::Watts, Self::Traffic, Self::Commit],
        }
    }
}

fn fields(terms: &PlanTerms, addons: usize) -> Vec<Field> {
    use Field as F;
    let mut out = vec![F::Price, F::Setup, F::OnSale];
    if terms.product != ProductKind::Colo {
        out.push(F::Pool);
    }
    out.extend(match terms.product {
        ProductKind::Dedicated => [F::Cores, F::Memory, F::Nvme, F::Ssd, F::Hdd, F::Ai].as_slice(),
        ProductKind::Vps => [F::Cores, F::Memory, F::Nvme, F::Ssd, F::Hdd].as_slice(),
        ProductKind::Service => [F::Nvme, F::Ssd, F::Hdd].as_slice(),
        ProductKind::Colo => [F::Units, F::Cage, F::Watts].as_slice(),
    });
    out.extend([F::Port, F::Traffic]);
    // Traffic is billed by what is moved, or by the 95th percentile.
    if terms.product != ProductKind::Service {
        out.push(F::Commit);
    }
    out.push(if terms.size.commit_mbps > 0 {
        F::OverageMbps
    } else {
        F::OverageTb
    });
    if terms.product == ProductKind::Colo {
        out.push(F::OverageKwh);
    }
    out.push(F::SellSmaller);
    out.extend(Extra::offered(terms).map(F::Upgrade));
    out.extend((0..addons).map(F::Addon));
    out.extend([F::Quarterly, F::Annual, F::Promo]);
    if terms.promo.is_some() {
        out.extend([F::PromoMonths, F::PromoDays]);
    }
    out.extend([F::Limit, F::Approval]);
    out
}

/// What a field is called and what it is set to.
fn shown(world: &World<'_>, strings: &Strings, terms: &PlanTerms, field: Field) -> [String; 2] {
    use Field as F;
    let text = |key: &str| strings.get(&format!("ui.business.field.{key}"));
    let yes = |on: bool| strings.get(if on { "ui.on" } else { "ui.off" });
    let size = &terms.size;
    let none = || strings.get("ui.none");
    let gb = |v: u32| {
        if v == 0 {
            none()
        } else {
            words::gigabytes(v.into())
        }
    };
    let off = |percent: u8| format!("{percent}%");
    match field {
        F::Pool => {
            let pool = terms.pool.and_then(|n| world.game.business().pool(n));
            [text("pool"), pool.map_or_else(none, |p| p.name.clone())]
        }
        F::Cores => [text("cores"), size.cores.to_string()],
        F::Memory => [text("memory"), gb(size.memory_gb)],
        F::Nvme => [text("nvme"), gb(size.nvme_gb)],
        F::Ssd => [text("ssd"), gb(size.ssd_gb)],
        F::Hdd => [text("hdd"), gb(size.hdd_gb)],
        F::Ai => [
            text("ai"),
            if size.ai_score == 0 {
                none()
            } else {
                size.ai_score.to_string()
            },
        ],
        F::Units => [text("units"), format!("{}U", size.units)],
        F::Cage => [text("cage"), size.cage_racks.to_string()],
        F::Watts => [text("watts"), quantity("w", size.watts.into())],
        F::Port => [text("port"), bandwidth(size.port_mbps.into())],
        F::Commit => [
            text("commit"),
            if size.commit_mbps == 0 {
                strings.get("ui.off")
            } else {
                bandwidth(size.commit_mbps.into())
            },
        ],
        F::OverageMbps => [text("overage_mbps"), money(terms.overage_mbps)],
        F::Traffic => [
            text("traffic"),
            if size.commit_mbps > 0 {
                strings.get("ui.business.by_percentile")
            } else if size.traffic_gb == 0 {
                strings.get("ui.business.unmetered")
            } else {
                words::gigabytes(size.traffic_gb.into())
            },
        ],
        F::Price => [text("price"), money(terms.price)],
        F::Setup => [text("setup"), money(terms.setup)],
        F::OverageTb => [text("overage_tb"), money(terms.overage_tb)],
        F::OverageKwh => [text("overage_kwh"), money(terms.overage_kwh)],
        F::Quarterly => [text("quarterly"), off(terms.quarterly_discount)],
        F::Annual => [text("annual"), off(terms.annual_discount)],
        F::Promo => [
            text("promo"),
            terms.promo.map_or_else(none, |p| off(p.percent)),
        ],
        F::PromoMonths => [
            text("promo_months"),
            terms.promo.map_or(0, |p| p.months).to_string(),
        ],
        F::PromoDays => [
            text("promo_days"),
            terms.promo.map_or(0, |p| p.days_left).to_string(),
        ],
        F::Limit => [
            text("limit"),
            if terms.limit == 0 {
                none()
            } else {
                terms.limit.to_string()
            },
        ],
        F::Approval => [text("approval"), yes(terms.approval)],
        F::OnSale => [text("on_sale"), yes(terms.on_sale)],
        F::SellSmaller => [text("sell_smaller"), yes(terms.sell_smaller)],
        F::Upgrade(extra) => {
            let mut upgrades = terms.upgrades;
            let cents = *extra.price(&mut upgrades);
            let price = if cents == 0 {
                none()
            } else {
                money(Money::from_cents(cents))
            };
            [text(extra.key()), price]
        }
        F::Addon(i) => {
            let Some((id, addon)) = offered(world, terms.product).nth(i) else {
                return [String::new(), String::new()];
            };
            let price = terms.addon(id).map_or_else(none, |a| money(a.price));
            [format!("+ {}", addon.name), price]
        }
    }
}

type AddonEntry<'a> = (
    &'a opendc_data::Id,
    &'a opendc_data::Entry<opendc_data::defs::Addon>,
);

fn offered<'a>(world: &World<'a>, product: ProductKind) -> impl Iterator<Item = AddonEntry<'a>> {
    world
        .registry
        .addon
        .iter()
        .filter(move |(_, a)| a.spec.products.contains(&product))
}

/// The pools a plan could be sold from.
fn suitable_pools(world: &World<'_>, terms: &PlanTerms) -> Vec<u32> {
    let business = world.game.business();
    let role = business.role_for(world.registry, terms);
    business
        .pools()
        .iter()
        .filter(|p| world.registry.os.get(&p.system).map(|o| o.spec.role) == role)
        .map(|p| p.number)
        .collect()
}

/// The amount a field holds, if it is one that is typed as a price. Nothing
/// means that what it is for is not offered.
fn amount(world: &World<'_>, terms: &PlanTerms, field: Field) -> Option<Option<Money>> {
    use Field as F;
    Some(match field {
        F::Price => Some(terms.price),
        F::Setup => Some(terms.setup),
        F::OverageTb => Some(terms.overage_tb),
        F::OverageMbps => Some(terms.overage_mbps),
        F::OverageKwh => Some(terms.overage_kwh),
        F::Upgrade(extra) => {
            let mut upgrades = terms.upgrades;
            let cents = *extra.price(&mut upgrades);
            (cents != 0).then(|| Money::from_cents(cents))
        }
        F::Addon(i) => {
            let (id, _) = offered(world, terms.product).nth(i)?;
            terms.addon(id).map(|a| a.price)
        }
        _ => return None,
    })
}

/// Sets a field to a price that was typed.
fn set_amount(world: &World<'_>, terms: &mut PlanTerms, field: Field, price: Money) {
    use Field as F;
    match field {
        F::Price => terms.price = price,
        F::Setup => terms.setup = price,
        F::OverageTb => terms.overage_tb = price,
        F::OverageMbps => terms.overage_mbps = price,
        F::OverageKwh => terms.overage_kwh = price,
        F::Upgrade(extra) => *extra.price(&mut terms.upgrades) = price.cents(),
        F::Addon(i) => {
            let Some((id, _)) = offered(world, terms.product).nth(i) else {
                return;
            };
            match terms.addons.iter_mut().find(|a| &a.addon == id) {
                Some(addon) => addon.price = price,
                None => terms.addons.push(PlanAddon {
                    addon: id.clone(),
                    price,
                }),
            }
        }
        _ => {}
    }
}

/// One press on a field, up or down.
fn change(world: &World<'_>, terms: &mut PlanTerms, field: Field, up: bool) {
    use Field as F;
    let size = |s: &mut u32, ladder: &[u32]| *s = step(ladder, *s, up);
    let small = |s: u8, ladder: &[u32]| step(ladder, s.into(), up) as u8;
    let sizing: &mut Sizing = &mut terms.size;
    match field {
        F::Pool => {
            let pools = suitable_pools(world, terms);
            let at = pools.iter().position(|&p| Some(p) == terms.pool);
            let count = pools.len();
            if count > 0 {
                let next = at.map_or(0, |i| (i + if up { 1 } else { count - 1 }) % count);
                terms.pool = Some(pools[next]);
            }
        }
        F::Cores => size(&mut sizing.cores, CORES),
        F::Memory => size(&mut sizing.memory_gb, MEMORY),
        F::Nvme => size(&mut sizing.nvme_gb, SSD),
        F::Ssd => size(&mut sizing.ssd_gb, SSD),
        F::Hdd => size(&mut sizing.hdd_gb, HDD),
        F::Ai => size(&mut sizing.ai_score, AI),
        // Space is either units in shared racks or racks in a cage.
        F::Units => {
            sizing.units = small(sizing.units, UNITS).max(1);
            sizing.cage_racks = 0;
        }
        F::Cage => {
            sizing.cage_racks = small(sizing.cage_racks, CAGES);
            sizing.units = u8::from(sizing.cage_racks == 0);
        }
        F::Watts => size(&mut sizing.watts, WATTS),
        F::Port => {
            size(&mut sizing.port_mbps, PORTS);
            sizing.commit_mbps = sizing.commit_mbps.min(sizing.port_mbps);
        }
        F::Traffic => {
            // Choosing an allowance turns burstable billing off.
            if sizing.commit_mbps > 0 {
                sizing.commit_mbps = 0;
                sizing.traffic_gb = 1000;
            } else {
                size(&mut sizing.traffic_gb, TRAFFIC);
            }
        }
        F::Commit => {
            size(&mut sizing.commit_mbps, COMMITS);
            sizing.commit_mbps = sizing.commit_mbps.min(sizing.port_mbps);
            if sizing.commit_mbps > 0 {
                sizing.traffic_gb = 0;
                if terms.overage_mbps == Money::ZERO {
                    terms.overage_mbps = Money::from_cents(25);
                }
            }
        }
        F::OverageMbps => terms.overage_mbps = moved(terms.overage_mbps, 5, up),
        F::Price => terms.price = price_moved(terms.price, up),
        F::Setup => terms.setup = price_moved(terms.setup, up),
        F::OverageTb => terms.overage_tb = moved(terms.overage_tb, 100, up),
        F::OverageKwh => terms.overage_kwh = moved(terms.overage_kwh, 1, up),
        F::Quarterly => terms.quarterly_discount = small(terms.quarterly_discount, DISCOUNTS),
        F::Annual => terms.annual_discount = small(terms.annual_discount, DISCOUNTS),
        F::Promo => {
            let old = terms.promo;
            let percent = small(old.map_or(0, |p| p.percent), PROMOS);
            terms.promo = (percent > 0).then(|| Promo {
                percent,
                months: old.map_or(1, |p| p.months),
                days_left: old.map_or(30, |p| p.days_left),
            });
        }
        F::PromoMonths => {
            if let Some(promo) = &mut terms.promo {
                promo.months = small(promo.months, PROMO_MONTHS);
            }
        }
        F::PromoDays => {
            if let Some(promo) = &mut terms.promo {
                let days = step(PROMO_DAYS, promo.days_left.into(), up);
                promo.days_left = days as u16;
            }
        }
        F::Limit => terms.limit = step(LIMITS, terms.limit.into(), up) as u16,
        F::Approval => terms.approval = !terms.approval,
        F::OnSale => terms.on_sale = !terms.on_sale,
        F::SellSmaller => terms.sell_smaller = !terms.sell_smaller,
        F::Upgrade(extra) => {
            let usual = extra.usual(world, terms);
            let price = extra.price(&mut terms.upgrades);
            *price = match (*price, up) {
                (0, true) => usual,
                (0, false) => 0,
                (cents, _) => price_moved(Money::from_cents(cents), up).cents().max(0),
            };
        }
        F::Addon(i) => {
            let Some((id, addon)) = offered(world, terms.product).nth(i) else {
                return;
            };
            match terms.addons.iter().position(|a| &a.addon == id) {
                // Below nothing, it is no longer offered.
                Some(at) if !up && terms.addons[at].price == Money::ZERO => {
                    terms.addons.remove(at);
                }
                Some(at) => {
                    let price = terms.addons[at].price;
                    terms.addons[at].price = price_moved(price, up);
                }
                None if up => terms.addons.push(PlanAddon {
                    addon: id.clone(),
                    price: Money::from_cents(addon.spec.market_cents),
                }),
                None => {}
            }
        }
    }
}

/// The first of `wanted`, `wanted 2` and so on that no plan has.
fn unused_name(world: &World<'_>, wanted: &str) -> String {
    (1_u32..)
        .map(|n| {
            let ending = if n == 1 {
                String::new()
            } else {
                format!(" {n}")
            };
            let room = MAX_NAME_CHARS - ending.len();
            let start: String = wanted.chars().take(room).collect();
            format!("{}{ending}", start.trim_end())
        })
        .find(|name| {
            let plans = world.game.business().plans();
            plans.iter().all(|p| &p.terms.name != name)
        })
        .expect("there are only so many plans")
}

/// What the market would pay for a plan's size.
fn market_rate(world: &World<'_>, terms: &PlanTerms) -> Money {
    let rate = going_rate(world.registry, terms);
    world.game.business().market_worth(rate)
}

/// A ready-made plan, priced for this game's market.
fn template_terms(world: &World<'_>, id: &Id) -> Option<PlanTerms> {
    let mut terms = terms_from_template(world.registry, id)?;
    let business = world.game.business();
    let worth = business.market_worth(terms.price);
    if worth != terms.price {
        // Whole units read better than cents left over from a percentage.
        terms.price = Money::from_cents((worth.cents() + 50) / 100 * 100);
    }
    for addon in &mut terms.addons {
        addon.price = business.market_worth(addon.price);
    }
    Some(terms)
}

/// A price against the going rate for the same thing with the same add-ons.
fn against_market(strings: &Strings, price: Money, rate: Money) -> (String, bool) {
    let percent = price.cents().saturating_mul(100) / rate.cents().max(1);
    let text = fill(
        strings,
        "ui.business.going_rate",
        &[&money(rate), &percent.to_string()],
    );
    (text, percent > 120)
}

impl Hud {
    pub(super) fn plans_tab(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let business = world.game.business();
        let state = &mut self.business.plans;
        if let Some(terms) = &state.expected
            && let Some(plan) = business.plans().iter().find(|p| &p.terms == terms)
        {
            state.wanted = Some(plan.number);
            state.expected = None;
        }
        let wanted = state.wanted.take();
        let open = wanted.or(state.draft.as_ref().map(|d| d.number));
        let plan = open
            .and_then(|n| business.plan(n))
            .or_else(|| business.plans().first());
        match plan {
            // Take a fresh copy when another plan is picked, and when the plan
            // itself changes: after saving, or as a promotion runs down.
            Some(plan) => {
                let stale = wanted.is_some()
                    || state.draft.as_ref().is_none_or(|d| {
                        d.number != plan.number || (d.terms == d.was && d.was != plan.terms)
                    });
                if stale {
                    state.draft = Some(Draft {
                        number: plan.number,
                        terms: plan.terms.clone(),
                        was: plan.terms.clone(),
                    });
                }
            }
            None => state.draft = None,
        }
        let adding = state.adding || state.draft.is_none();

        let list = Rect::new(area.x, area.y, LIST, area.h - BUTTON - 2);
        let plans = business.plans();
        let cards: Vec<finder::Card> = plans
            .iter()
            .map(|plan| {
                let terms = &plan.terms;
                let on = if terms.on_sale {
                    (0, "ui.find.on_sale")
                } else {
                    (1, "ui.find.off_sale")
                };
                finder::Card {
                    name: terms.name.clone(),
                    words: words::kind(
                        world.registry,
                        strings,
                        terms.product,
                        terms.service.as_ref(),
                    ),
                    tags: vec![
                        vec![(terms.product as i64, words::product(strings, terms.product))],
                        vec![(on.0, strings.get(on.1))],
                    ],
                    keys: vec![
                        terms.price.cents(),
                        business.subscribers(plan.number) as i64,
                    ],
                }
            })
            .collect();
        let bar = finder::Bar {
            filters: &finder::names(strings, &["product", "state"]),
            sorts: &[
                finder::sort(strings, "listed", finder::By::Given),
                finder::sort(strings, "name", finder::By::Name),
                finder::sort(strings, "cheapest", finder::By::Low(0)),
                finder::sort(strings, "dearest", finder::By::High(0)),
                finder::sort(strings, "clients", finder::By::High(1)),
            ],
        };
        let found = finder::find(
            pass,
            strings,
            &mut self.finds,
            "plans",
            "business.plans.find",
            list,
            &bar,
            &cards,
        );
        let (shown, list) = (found.shown, found.rest);
        if found.changed {
            pass.scroll_to_top(PLANS);
        }
        let selected = state
            .draft
            .as_ref()
            .filter(|_| !adding)
            .and_then(|d| shown.iter().position(|&i| plans[i].number == d.number));
        let clicked = pass.list(
            PLANS,
            list,
            TALL_ROW,
            shown.len(),
            Some(selected.unwrap_or(usize::MAX)),
            |pass, at, row, _| {
                let i = shown[at];
                let terms = &plans[i].terms;
                let count = business.subscribers(plans[i].number).to_string();
                let what = words::kind(
                    world.registry,
                    strings,
                    terms.product,
                    terms.service.as_ref(),
                );
                let key = if terms.on_sale {
                    "ui.business.plan_line"
                } else {
                    "ui.business.plan_off"
                };
                let under = fill(strings, key, &[&what, &count]);
                let price = money(terms.price);
                let colors = row_colors(selected == Some(at));
                tall_row(pass, row, colors, [&terms.name, &price], &under);
            },
        );
        if shown.is_empty() && !plans.is_empty() {
            finder::nothing(pass, strings, list);
        }
        if let Some(i) = clicked.map(|i| shown[i]) {
            state.open(plans[i].number);
            pass.scroll_to_top(FIELDS);
        }
        let new = Rect::new(area.x, list.bottom() + 2, LIST, BUTTON);
        let label = strings.get("ui.business.new_plan");
        if pass.button(WidgetId("business.new_plan", 0), new, &label, adding, "") {
            state.adding = true;
        }

        let rest = Rect::new(area.x + LIST + 4, area.y, area.w - LIST - 4, area.h);
        if adding {
            self.new_plan(pass, world, rest, actions);
        } else {
            self.edit_plan(pass, world, rest, actions);
        }
    }

    fn new_plan(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let state = &mut self.business.plans;
        let mut templates: Vec<_> = world
            .registry
            .plan_template
            .iter()
            .map(|(id, e)| (id, e.spec.product, e.spec.price_cents))
            .collect();
        templates.sort_by_key(|&(id, product, price)| (product, price, id));
        if templates.is_empty() {
            return;
        }
        let mut chosen = state.template.min(templates.len() - 1);
        let column_of_plans = Rect::new(area.x, area.y, area.w - SIDE - 4, area.h);
        let cards: Vec<finder::Card> = templates
            .iter()
            .map(|&(id, product, price)| {
                let Some(terms) = template_terms(world, id) else {
                    return finder::Card::default();
                };
                finder::Card {
                    name: terms.name.clone(),
                    words: format!(
                        "{} {}",
                        words::kind(world.registry, strings, product, terms.service.as_ref()),
                        words::size(strings, product, &terms.size),
                    ),
                    tags: vec![vec![(product as i64, words::product(strings, product))]],
                    keys: vec![price],
                }
            })
            .collect();
        let bar = finder::Bar {
            filters: &finder::names(strings, &["product"]),
            sorts: &[
                finder::sort(strings, "listed", finder::By::Given),
                finder::sort(strings, "name", finder::By::Name),
                finder::sort(strings, "cheapest", finder::By::Low(0)),
                finder::sort(strings, "dearest", finder::By::High(0)),
            ],
        };
        let found = finder::find(
            pass,
            strings,
            &mut self.finds,
            "templates",
            "business.templates.find",
            column_of_plans,
            &bar,
            &cards,
        );
        let (shown, list) = (found.shown, found.rest);
        if found.changed {
            pass.scroll_to_top(TEMPLATES);
            chosen = finder::keep(chosen, shown.iter().copied());
            state.template = chosen;
        }
        let at = shown.iter().position(|&i| i == chosen);
        let clicked = pass.list(
            TEMPLATES,
            list,
            TALL_ROW,
            shown.len(),
            Some(at.unwrap_or(usize::MAX)),
            |pass, i, row, _| {
                let i = shown[i];
                let Some(terms) = template_terms(world, templates[i].0) else {
                    return;
                };
                let price = money(terms.price);
                let under = words::size(strings, terms.product, &terms.size);
                let colors = row_colors(i == chosen);
                tall_row(pass, row, colors, [&terms.name, &price], &under);
            },
        );
        if shown.is_empty() {
            finder::nothing(pass, strings, list);
        }
        if let Some(i) = clicked.map(|i| shown[i]) {
            state.template = i;
        }
        let Some(mut terms) = template_terms(world, templates[chosen].0) else {
            return;
        };
        terms.pool = suitable_pools(world, &terms).first().copied();
        terms.name = unused_name(world, &terms.name);
        let x = column_of_plans.right() + 4;
        let mut column = Column::new(Rect::new(x, area.y, area.right() - x, area.h));
        column.text(pass, &terms.name, theme::HEADING);
        let what = words::kind(
            world.registry,
            strings,
            terms.product,
            terms.service.as_ref(),
        );
        column.text(pass, &what, theme::TEXT_SOFT);
        column.gap();
        let size = words::size(strings, terms.product, &terms.size);
        column.text(pass, &size, theme::TEXT);
        column.gap();
        let price = strings.with("ui.business.a_month", &money(terms.price));
        column.text(pass, &price, theme::MONEY);
        let rate = market_rate(world, &terms);
        let (text, _) = against_market(strings, terms.price, rate);
        column.text(pass, &text, theme::TEXT_SOFT);
        column.gap();
        match world.game.business().role_for(world.registry, &terms) {
            Some(role) => {
                let pool = terms.pool.and_then(|n| world.game.business().pool(n));
                let text = match pool {
                    Some(pool) => strings.with("ui.business.sold_from", &pool.name),
                    None => strings.with("ui.business.needs_pool", &words::role(strings, role)),
                };
                column.text(pass, &text, theme::TEXT);
            }
            None => {
                column.text(pass, &strings.get("ui.business.colo_help"), theme::TEXT);
                // Said before it is offered: what clients bring is new.
                let network = world.game.network(world.registry);
                if world.game.plant().router_rule() && !has_router(world, &network) {
                    let text = strings.get("ui.business.colo_router");
                    column.text(pass, &text, theme::WARNING);
                }
            }
        }
        let rect = Rect::new(x, area.bottom() - BUTTON, area.right() - x, BUTTON);
        let label = strings.get("ui.business.offer_plan");
        let before = actions.len();
        command_button(
            pass,
            strings,
            world,
            (WidgetId("business.offer", 0), rect),
            &label,
            Command::SavePlan {
                number: None,
                terms: Box::new(terms.clone()),
                keep_old_prices: false,
            },
            actions,
        );
        if actions.len() > before {
            state.expect(&terms);
        }
    }

    fn edit_plan(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let state = &mut self.business.plans;
        let Some(draft) = &mut state.draft else {
            return;
        };
        let addons = offered(world, draft.terms.product).count();
        let rows = fields(&draft.terms, addons);
        let list = Rect::new(area.x, area.y, area.w - SIDE - 4, area.h);
        let mut pressed = None;
        // The box that has the keyboard after this pass, and whether what is
        // in it has changed.
        let mut typed: Option<(Field, String, bool)> = None;
        let typing = state.typing.as_ref();
        let tip = strings.get("ui.business.price_help");
        let terms = &draft.terms;
        let was = &draft.was;
        pass.list(FIELDS, list, ROW, rows.len(), None, |pass, i, row, _| {
            let field = rows[i];
            let [name, value] = shown(world, strings, terms, field);
            let changed = shown(world, strings, was, field)[1] != value;
            let name = pass.font().fit(&name, row.w - 130);
            pass.text(row.x + 3, row.y + 4, &name, theme::TEXT);
            let (less, more) = (row.right() - 124, row.right() - 16);
            let color = if changed { theme::HEADING } else { theme::TEXT };
            if amount(world, terms, field).is_some() {
                let held = typing.filter(|t| t.field == field);
                let mut text = held.map_or_else(|| value.clone(), |t| t.text.clone());
                let was = text.clone();
                let id = WidgetId("business.price", i as u32);
                let rect = Rect::new(less + 16, row.y + 1, more - less - 18, ROW - 2);
                if pass.text_field(id, rect, &mut text, MOST_PRICE, &tip) {
                    match held {
                        // Taking up the box empties it, ready for a price.
                        None => typed = Some((field, String::new(), false)),
                        Some(_) => {
                            text.retain(crate::locale::in_a_price);
                            let changed = text != was;
                            typed = Some((field, text, changed));
                        }
                    }
                }
                if changed {
                    pass.fill(Rect::new(rect.x - 1, rect.bottom(), rect.w + 2, 1), color);
                }
            } else {
                let value = pass.font().fit(&value, more - less - 18);
                let x = (less + 14 + more - pass.font().width(&value)) / 2;
                pass.text(x, row.y + 4, &value, color);
            }
            for (up, x, sign) in [(false, less, "<"), (true, more, ">")] {
                let id = WidgetId("business.field", (i * 2 + usize::from(up)) as u32);
                let rect = Rect::new(x, row.y + 1, 14, ROW - 2);
                if pass.button(id, rect, sign, false, "") {
                    pressed = Some((field, up));
                }
            }
        });
        match typed {
            Some((field, text, changed)) => {
                let before = match state.typing.take() {
                    Some(held) if held.field == field => held.before,
                    _ => draft.terms.clone(),
                };
                if changed {
                    draft.terms.clone_from(&before);
                    if let Some(price) = parse_money(&text) {
                        set_amount(world, &mut draft.terms, field, price);
                    }
                }
                state.typing = Some(Typing {
                    field,
                    text,
                    before,
                });
            }
            None => state.typing = None,
        }
        if let Some((field, up)) = pressed {
            change(world, &mut draft.terms, field, up);
        }

        let x = list.right() + 4;
        let side = Rect::new(x, area.y, area.right() - x, area.h);
        let mut column = Column::new(side);
        let tip = strings.get("ui.business.rename_plan");
        let id = WidgetId("business.plan_name", draft.number);
        column.field(pass, id, &mut draft.terms.name, &tip);
        let terms = &draft.terms;
        let what = words::kind(
            world.registry,
            strings,
            terms.product,
            terms.service.as_ref(),
        );
        column.text(pass, &what, theme::TEXT_SOFT);
        column.gap();
        let rate = market_rate(world, terms);
        let (text, dear) = against_market(strings, terms.price, rate);
        let color = if dear { theme::WARNING } else { theme::TEXT };
        column.text(pass, &text, color);
        column.gap();
        let size = &terms.size;
        if size.commit_mbps > 0 {
            let flat = words::gigabytes(u64::from(size.commit_mbps) * u64::from(GB_PER_MBPS));
            let text = fill(
                strings,
                "ui.business.burst_help",
                &[
                    &bandwidth(size.commit_mbps.into()),
                    &bandwidth(size.port_mbps.into()),
                    &flat,
                ],
            );
            column.text(pass, &text, theme::TEXT_SOFT);
            column.gap();
        } else if size.traffic_gb > 0 {
            // The steady rate that would just use the allowance up.
            let flat = (size.traffic_gb / GB_PER_MBPS).max(1);
            let text = fill(
                strings,
                "ui.business.transfer_help",
                &[
                    &words::gigabytes(size.traffic_gb.into()),
                    &bandwidth(flat.into()),
                ],
            );
            column.text(pass, &text, theme::TEXT_SOFT);
            column.gap();
        }
        for addon in &terms.addons {
            if let Some(entry) = world.registry.addon.get(&addon.addon) {
                let cost = money(Money::from_cents(entry.spec.cost_cents));
                let line = fill(
                    strings,
                    "ui.business.addon_cost",
                    &[name_of(world.registry, &addon.addon), &cost],
                );
                column.text(pass, &line, theme::TEXT_SOFT);
            }
        }
        let number = draft.number;
        let sold = world.game.business().subscribers(number);
        let dirty = draft.terms != draft.was;

        let mut y = side.bottom() - 5 * (BUTTON + 2);
        let mut slot = || {
            let rect = Rect::new(side.x, y, side.w, BUTTON);
            y += BUTTON + 2;
            rect
        };
        let keep = slot();
        if sold > 0 {
            let label = strings.get("ui.business.keep_prices");
            let tip = strings.get("ui.business.keep_prices_help");
            let id = WidgetId("business.keep", 0);
            if pass.button(id, keep, &label, state.keep_old_prices, &tip) {
                state.keep_old_prices = !state.keep_old_prices;
            }
            if state.keep_old_prices {
                pass.fill(Rect::new(keep.x + 5, keep.y + 6, 4, 4), theme::MONEY);
            }
        }
        let save = Command::SavePlan {
            number: Some(number),
            terms: Box::new(draft.terms.clone()),
            keep_old_prices: state.keep_old_prices,
        };
        let rect = slot();
        let label = strings.get("ui.business.save_plan");
        let id = WidgetId("business.save", 0);
        if dirty {
            let before = actions.len();
            let error = command_button(pass, strings, world, (id, rect), &label, save, actions);
            if let Some(error) = error {
                column.text(pass, &strings.get(error.key()), theme::WARNING);
            }
            if actions.len() > before {
                draft.was = draft.terms.clone();
            }
        } else {
            crate::hud::servers::action_button(pass, id, rect, &label, false, "");
        }
        let rect = slot();
        let label = strings.get("ui.business.undo");
        let id = WidgetId("business.undo", 0);
        if crate::hud::servers::action_button(pass, id, rect, &label, dirty, "") {
            // The next pass takes a fresh copy.
            state.wanted = Some(number);
        }
        // A copy of the plan as it stands in the editor, offered under a new name.
        let mut copy = draft.terms.clone();
        copy.name = strings.with("ui.business.copy_name", &draft.terms.name);
        let rect = slot();
        command_button(
            pass,
            strings,
            world,
            (WidgetId("business.copy_plan", 0), rect),
            &strings.get("ui.business.copy_plan"),
            Command::SavePlan {
                number: None,
                terms: Box::new(copy),
                keep_old_prices: false,
            },
            actions,
        );
        let rect = slot();
        command_button(
            pass,
            strings,
            world,
            (WidgetId("business.delete_plan", 0), rect),
            &strings.get("ui.business.delete_plan"),
            Command::DeletePlan { plan: number },
            actions,
        );
    }
}
