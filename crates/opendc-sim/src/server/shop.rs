//! Saved designs and everything on order.

use opendc_data::defs::SlotKind;
use opendc_data::{Date, Id, Registry};
use serde::{Deserialize, Serialize};

use super::{Design, part_listing, report, unavailable};
use crate::campus::{CREW_ARRIVAL_MINUTES, Caller, FRONT_MINUTES, Street};
use crate::command::valid_name;
use crate::plant::{ClientGear, NetBuild, NetDesign, net_report};
use crate::{CommandError, Money};

pub const MAX_DESIGNS: usize = 100;
/// Orders on the way at once.
pub const MAX_ORDERS: usize = 100;
/// Servers in one order.
pub const MAX_ORDER_COUNT: u8 = 20;
/// Ready-made parts in one order.
pub const MAX_PART_COUNT: u16 = 100;
/// Picking and packing ready-made parts, once they are in.
pub const HANDLING_MINUTES: u64 = 60;
/// Putting a server together, once its parts are in.
pub const ASSEMBLY_MINUTES: u64 = 2 * 60;
/// Carrying a delivery from the pull-over lane to the door.
pub const CARRY_MINUTES: u64 = FRONT_MINUTES as u64;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedDesign {
    pub number: u32,
    pub name: String,
    pub design: Design,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedNetDesign {
    pub number: u32,
    pub name: String,
    pub design: NetDesign,
}

/// Something that can be ordered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Goods {
    /// A server, put together to order.
    Server(Box<Design>),
    /// A colocation client's own hardware, on its way to be racked.
    Client(ClientGear),
    /// Anything sold ready-made.
    Part {
        part: Id,
        /// For cable, the length. Otherwise zero.
        length_m: u16,
    },
    /// A modular core switch or router, put together to order.
    Chassis(Box<NetDesign>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    pub goods: Goods,
    pub count: u16,
    pub paid_each: Money,
}

/// Things that have been paid for and not yet delivered. One truck brings
/// them all.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Order {
    pub number: u32,
    /// For servers, the name they will have.
    pub name: String,
    pub lines: Vec<Line>,
    pub ordered_tick: u64,
    pub arrives_tick: u64,
    /// Parts the game ordered for a cabling job. Such an order cannot be
    /// cancelled, as the job counts on it.
    pub supplies: bool,
    /// Ordered before routers were required: what comes is exempt.
    #[serde(default)]
    pub exempt: bool,
    /// Ordered before spare cables followed spanning tree.
    #[serde(default)]
    pub before_trees: bool,
}

impl Order {
    /// What was paid for all of it.
    pub fn paid(&self) -> Money {
        self.lines.iter().fold(Money::ZERO, |sum, line| {
            sum.plus(times(line.paid_each, line.count))
        })
    }

    /// The number of things in it.
    pub fn count(&self) -> u32 {
        self.lines.iter().map(|l| u32::from(l.count)).sum()
    }
}

/// Something sold, waiting for its buyer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaleLine {
    pub goods: Goods,
    /// What a server is called.
    pub name: String,
    pub count: u16,
    /// What was offered for all of it,
    pub quoted: Money,
    /// and what the buyer will pay once they have tested it.
    pub price: Money,
}

/// What one buyer will collect and pay for. One truck takes it all.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sale {
    pub number: u32,
    pub lines: Vec<SaleLine>,
    pub sold_tick: u64,
    pub collects_tick: u64,
}

impl Sale {
    /// The number of things in it.
    pub fn count(&self) -> u32 {
        self.lines.iter().map(|l| u32::from(l.count)).sum()
    }

    /// What was offered for all of it. What is paid may be less.
    pub fn quoted(&self) -> Money {
        self.lines
            .iter()
            .fold(Money::ZERO, |sum, l| sum.plus(l.quoted))
    }

    /// What the buyer pays on collecting it.
    pub fn price(&self) -> Money {
        self.lines
            .iter()
            .fold(Money::ZERO, |sum, l| sum.plus(l.price))
    }
}

/// What a supplier's wait comes to, in percent of what it says: from the
/// first to the second, in steps of [`LEAD_STEP`], each as likely.
pub const LEAD_SPREAD: (u64, u64) = (80, 140);
pub const LEAD_STEP: u64 = 5;
/// What the dice of delivery times start from.
const LEAD_SEED: u64 = 0x1EAD_71E5;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shop {
    designs: Vec<SavedDesign>,
    orders: Vec<Order>,
    /// What has been sold and not yet collected.
    #[serde(default)]
    sales: Vec<Sale>,
    /// The last number given to a design or an order.
    numbered: u32,
    /// Percent taken off the wait for deliveries.
    haste: u8,
    /// What servers and parts cost, in percent of list price.
    #[serde(default = "list_price")]
    parts_percent: u16,
    /// Saved designs of modular switches and routers.
    #[serde(default)]
    net_designs: Vec<SavedNetDesign>,
    /// The kind of part that is on sale, and the percent off.
    #[serde(default)]
    sale: Option<(String, u8)>,
    /// Orders go by rush delivery: half the wait, for half as much again.
    #[serde(default)]
    rush: bool,
    /// How long deliveries to this site take, in percent of the usual wait.
    #[serde(default = "list_price")]
    delivery_percent: u16,
}

impl Shop {
    /// The shop of a new site: the same saved designs, prices and delivery
    /// terms, and nothing on order.
    pub(crate) fn branch(&self) -> Self {
        let mut shop = self.clone();
        shop.orders.clear();
        shop.sales.clear();
        shop.sale = None;
        shop.delivery_percent = list_price();
        shop
    }
}

const fn list_price() -> u16 {
    100
}

impl Default for Shop {
    fn default() -> Self {
        Self {
            designs: Vec::new(),
            orders: Vec::new(),
            sales: Vec::new(),
            numbered: 0,
            haste: 0,
            parts_percent: list_price(),
            net_designs: Vec::new(),
            sale: None,
            rush: false,
            delivery_percent: list_price(),
        }
    }
}

fn times(amount: Money, count: u16) -> Money {
    Money::from_cents(amount.cents().saturating_mul(i64::from(count)))
}

/// What one of some goods costs. A cable is priced by its ends and its length.
pub fn goods_price(registry: &Registry, goods: &Goods) -> Option<Money> {
    match goods {
        Goods::Server(design) => price(registry, design),
        Goods::Client(_) => Some(Money::ZERO),
        Goods::Chassis(design) => net_price(registry, &design.build),
        Goods::Part { part, length_m } => {
            let listing = registry.listing(part)?;
            let per_metre = registry
                .cable
                .get(part)
                .map_or(0, |c| c.spec.item.price_per_m);
            let units = listing
                .price
                .saturating_add(per_metre.saturating_mul(i64::from(*length_m)));
            Some(Money::from_units(units))
        }
    }
}

/// What a chassis and all its modules cost together, if all of them exist.
pub fn net_price(registry: &Registry, build: &NetBuild) -> Option<Money> {
    build.parts().try_fold(Money::ZERO, |sum, id| {
        let listing = registry.listing(id)?;
        Some(sum.plus(Money::from_units(listing.price)))
    })
}

/// How long from ordering a modular device to its delivery: the slowest part
/// sets the date, and then it is put together.
pub fn net_delivery_minutes(registry: &Registry, build: &NetBuild) -> u64 {
    let slowest = build
        .parts()
        .filter_map(|id| registry.listing(id))
        .map(|listing| listing.lead_hours)
        .max()
        .unwrap_or(0);
    u64::from(slowest) * 60 + ASSEMBLY_MINUTES
}

/// How long from ordering some goods to their delivery.
pub fn goods_minutes(registry: &Registry, goods: &Goods) -> u64 {
    match goods {
        Goods::Server(design) => delivery_minutes(registry, design),
        // The client says when it will come.
        Goods::Client(_) => HANDLING_MINUTES,
        Goods::Chassis(design) => net_delivery_minutes(registry, &design.build),
        Goods::Part { part, .. } => {
            let hours = registry.listing(part).map_or(0, |l| l.lead_hours);
            u64::from(hours) * 60 + HANDLING_MINUTES
        }
    }
}

/// What suppliers go by in deciding whether to sell to a company: its
/// reputation, and what its lab has worked out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trust {
    pub reputation: u32,
    /// The projects done, as bits by their place in the content's list.
    done: u64,
}

impl Trust {
    pub const fn new(reputation: u32, done: u64) -> Self {
        Self { reputation, done }
    }

    /// Whether a project is done. One that is not in the content counts as
    /// not done.
    pub fn has(self, registry: &Registry, project: &Id) -> bool {
        registry
            .research
            .keys()
            .position(|id| id == project)
            .is_some_and(|at| at < 64 && self.done >> at & 1 == 1)
    }
}

/// A plain reputation, with every project counted as done.
impl From<u32> for Trust {
    fn from(reputation: u32) -> Self {
        Self::new(reputation, u64::MAX)
    }
}

/// What keeps a part from being sold to a company, if anything.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaleLock {
    Reputation(u32),
    Research(Id),
}

/// Why suppliers will not sell a part to a company, if they will not.
pub fn lock_on(registry: &Registry, part: &Id, trust: impl Into<Trust>) -> Option<SaleLock> {
    let trust = trust.into();
    let listing = registry.listing(part)?;
    if listing.reputation > trust.reputation {
        return Some(SaleLock::Reputation(listing.reputation));
    }
    let wanted = listing.research.as_ref()?;
    (!trust.has(registry, wanted)).then(|| SaleLock::Research(wanted.clone()))
}

/// What refuses an order of a part, if anything does.
pub(crate) fn lock_error(registry: &Registry, part: &Id, trust: Trust) -> Result<(), CommandError> {
    match lock_on(registry, part, trust) {
        None => Ok(()),
        Some(SaleLock::Reputation(_)) => Err(CommandError::NeedsReputation),
        Some(SaleLock::Research(_)) => Err(CommandError::NeedsResearch),
    }
}

/// Whether suppliers sell a part to a company this much trusted.
pub fn trusted_with(registry: &Registry, part: &Id, trust: impl Into<Trust>) -> bool {
    lock_on(registry, part, trust).is_none()
}

/// Whether a part can be bought on a date in the size asked for.
fn check_part(
    registry: &Registry,
    date: Date,
    part: &Id,
    length_m: u16,
) -> Result<(), CommandError> {
    check_stock(registry, part, length_m)?;
    let listing = registry.listing(part).ok_or(CommandError::UnknownItem)?;
    let early = listing.available_from.is_some_and(|from| date < from);
    let late = listing.available_until.is_some_and(|until| date > until);
    if early || late {
        return Err(CommandError::NotSold);
    }
    Ok(())
}

/// Whether a part is one that is kept in the store, in the size asked for.
pub(crate) fn check_stock(
    registry: &Registry,
    part: &Id,
    length_m: u16,
) -> Result<(), CommandError> {
    let sold = [
        registry.rack.contains_key(part),
        registry.switch.contains_key(part),
        registry.pdu.contains_key(part),
        registry.panel.contains_key(part),
        registry.breaker.contains_key(part),
        // Kept for tower cases to stand on.
        registry.rack_shelf.contains_key(part),
        registry.power_unit.contains_key(part),
        // What is fitted to a rack is bought as it is fitted.
        registry
            .cooling_unit
            .get(part)
            .is_some_and(|u| !u.spec.item.role.fits_a_rack()),
        registry.cable.contains_key(part),
        // Modules of a modular switch or router, to change or to add.
        registry.net_module.contains_key(part),
        registry.transceiver.contains_key(part),
        // Spares, for when one dies.
        registry.drive.contains_key(part),
        registry.psu.contains_key(part),
    ];
    if !sold.contains(&true) {
        return Err(CommandError::UnknownItem);
    }
    match registry.cable.get(part) {
        Some(cable) if !cable.spec.item.lengths_m.contains(&length_m) => {
            return Err(CommandError::NoCableLength);
        }
        None if length_m != 0 => return Err(CommandError::NoCableLength),
        _ => {}
    }
    Ok(())
}

/// What every part of a design costs together, if all of them exist.
pub fn price(registry: &Registry, design: &Design) -> Option<Money> {
    price_off(registry, design, |_| 0)
}

/// What every part of a design costs together, with some percent off each
/// part.
fn price_off(registry: &Registry, design: &Design, off: impl Fn(&Id) -> u8) -> Option<Money> {
    let nodes = registry
        .chassis
        .get(&design.chassis)
        .map_or(1, |c| i64::from(c.spec.item.nodes.max(1)));
    // One case and one set of supplies. Everything else, once for each node.
    let shared =
        std::iter::once((&design.chassis, 1)).chain(std::iter::once((&design.board, nodes)));
    let fitted = design.parts().iter().map(|fit| {
        let count = if fit.slot.kind == SlotKind::Psu {
            1
        } else {
            nodes
        };
        (&fit.part, count)
    });
    shared
        .chain(fitted)
        .try_fold(Money::ZERO, |sum, (id, count)| {
            let listing = part_listing(registry, id)?;
            let each = discounted(Money::from_units(listing.price), off(id));
            Some(sum.plus(Money::from_cents(each.cents().saturating_mul(count))))
        })
}

fn discounted(price: Money, off: u8) -> Money {
    Money::from_cents(price.cents() * (100 - i64::from(off.min(100))) / 100)
}

/// How long from ordering to delivery. The part that takes longest to come
/// sets the date.
pub fn delivery_minutes(registry: &Registry, design: &Design) -> u64 {
    let slowest = parts_of(design)
        .filter_map(|id| part_listing(registry, id))
        .map(|listing| listing.lead_hours)
        .max()
        .unwrap_or(0);
    u64::from(slowest) * 60 + ASSEMBLY_MINUTES
}

fn parts_of(design: &Design) -> impl Iterator<Item = &Id> {
    [&design.chassis, &design.board]
        .into_iter()
        .chain(design.parts().iter().map(|fit| &fit.part))
}

impl Shop {
    /// Saved designs, oldest first.
    pub fn designs(&self) -> &[SavedDesign] {
        &self.designs
    }

    pub fn design(&self, number: u32) -> Option<&SavedDesign> {
        self.designs.iter().find(|d| d.number == number)
    }

    /// A list price as this game's suppliers charge it.
    pub fn charged(&self, list: Money) -> Money {
        Money::from_cents(list.cents().saturating_mul(self.parts_percent.into()) / 100)
    }

    /// What one of some goods costs to order.
    pub fn goods_price(&self, registry: &Registry, goods: &Goods) -> Option<Money> {
        match goods {
            Goods::Server(design) => self.price(registry, design),
            Goods::Part { part, .. } => {
                goods_price(registry, goods).map(|p| self.charged(discounted(p, self.off(part))))
            }
            _ => goods_price(registry, goods).map(|p| self.charged(p)),
        }
    }

    /// The kind of part on sale, and the percent off.
    pub fn sale(&self) -> Option<(&str, u8)> {
        self.sale.as_ref().map(|(kind, off)| (kind.as_str(), *off))
    }

    pub(crate) fn set_sale(&mut self, sale: Option<(String, u8)>) {
        self.sale = sale;
    }

    /// The percent off a part that is on sale.
    pub fn off(&self, part: &Id) -> u8 {
        match &self.sale {
            Some((kind, off)) if part.kind() == kind => *off,
            _ => 0,
        }
    }

    /// What a server of a design costs to order.
    pub fn price(&self, registry: &Registry, design: &Design) -> Option<Money> {
        price_off(registry, design, |part| self.off(part)).map(|p| self.charged(p))
    }

    pub(crate) fn set_parts_percent(&mut self, percent: u16) {
        self.parts_percent = percent;
    }

    /// Marks what is already on its way as bought before routers were needed.
    pub(crate) fn exempt_pending(&mut self) {
        for order in &mut self.orders {
            order.exempt = true;
        }
    }

    /// Marks what is already on its way as bought before spanning tree.
    pub(crate) fn pend_before_trees(&mut self) {
        for order in &mut self.orders {
            order.before_trees = true;
        }
    }

    pub(crate) fn end_exemptions(&mut self) {
        for order in &mut self.orders {
            order.exempt = false;
            order.before_trees = false;
        }
    }

    /// Orders on the way, oldest first.
    pub fn orders(&self) -> &[Order] {
        &self.orders
    }

    /// What has been sold and waits to be collected, oldest first.
    pub fn sales(&self) -> &[Sale] {
        &self.sales
    }

    /// Takes in something sold. A buyer comes a day or two later, and takes
    /// with them what else is sold before their truck sets out.
    pub(crate) fn add_sale(&mut self, now: u64, line: SaleLine) {
        let open = self.sales.last_mut().filter(|s| !collects_soon(s, now));
        if let Some(sale) = open {
            sale.lines.push(line);
            return;
        }
        let number = self.next_number();
        let day = u64::from(crate::TICKS_PER_DAY);
        self.sales.push(Sale {
            number,
            lines: vec![line],
            sold_tick: now,
            collects_tick: now + day + u64::from(number % 24) * 60,
        });
    }

    /// Hands over to buyers whose trucks have come.
    pub(crate) fn step_sales(&mut self, now: u64, street: &mut Street) -> Vec<Sale> {
        for sale in &mut self.sales {
            let caller = Caller::Collection(sale.number);
            let there = street.truck(caller).is_some_and(|t| t.space.is_some());
            if !there && collects_soon(sale, now) {
                let left = CREW_ARRIVAL_MINUTES - street.progress(caller);
                let soonest = now + u64::from(left) + CARRY_MINUTES;
                sale.collects_tick = sale.collects_tick.max(soonest);
            }
        }
        let mut collected = Vec::new();
        while let Some(index) = self.sales.iter().position(|s| s.collects_tick <= now) {
            let sale = self.sales.remove(index);
            street.leave(Caller::Collection(sale.number), now);
            collected.push(sale);
        }
        collected
    }

    /// Takes away every order but those numbered, and returns them.
    pub(crate) fn take_orders_but(&mut self, keep: &std::collections::BTreeSet<u32>) -> Vec<Order> {
        let (stay, go) = std::mem::take(&mut self.orders)
            .into_iter()
            .partition(|o| keep.contains(&o.number));
        self.orders = stay;
        go
    }

    fn next_number(&mut self) -> u32 {
        self.numbered += 1;
        self.numbered
    }

    /// How long goods ordered at a moment take to come: the supplier's usual
    /// wait, longer or shorter as luck has it that day, then as short as
    /// logistics and rush delivery make it. One day's luck holds for all
    /// suppliers, so what is ordered together still comes in the order that
    /// was quoted. What a client sends comes when they say.
    fn wait_for(&self, registry: &Registry, goods: &Goods, now: u64) -> u64 {
        let minutes = goods_minutes(registry, goods);
        if matches!(goods, Goods::Client(_)) {
            return minutes;
        }
        let day = (now / u64::from(crate::TICKS_PER_DAY)) as u32;
        let steps = (LEAD_SPREAD.1 - LEAD_SPREAD.0) / LEAD_STEP + 1;
        let roll = crate::business::dice(LEAD_SEED, day, 0, steps as u32);
        let percent = LEAD_SPREAD.0 + u64::from(roll) * LEAD_STEP;
        self.hurried(minutes * percent / 100)
    }

    /// A wait for a delivery, as short as logistics can make it.
    pub fn hurried(&self, minutes: u64) -> u64 {
        let minutes = minutes * u64::from(self.delivery_percent) / 100;
        let minutes = minutes * u64::from(100 - self.haste.min(90)) / 100;
        if self.rush { minutes / 2 } else { minutes }
    }

    /// Whether new orders go by rush delivery.
    pub fn rush(&self) -> bool {
        self.rush
    }

    pub(crate) fn set_rush(&mut self, rush: bool) {
        self.rush = rush;
    }

    /// What rush delivery adds to a price, in percent.
    pub const RUSH_PERCENT: i64 = 50;

    fn with_rush(&self, price: Money) -> Money {
        if self.rush {
            Money::from_cents(price.cents() * (100 + Self::RUSH_PERCENT) / 100)
        } else {
            price
        }
    }

    /// How long deliveries take here, in percent of the usual wait.
    pub fn delivery_percent(&self) -> u16 {
        self.delivery_percent
    }

    pub(crate) fn set_delivery_percent(&mut self, percent: u16) {
        self.delivery_percent = percent;
    }

    pub(crate) fn set_haste(&mut self, percent: u8) {
        self.haste = percent;
    }

    /// Saves a new design, or replaces the one with the given number. A design
    /// need not be finished to be saved.
    pub(crate) fn save(
        &mut self,
        number: Option<u32>,
        name: &str,
        design: &Design,
    ) -> Result<(), CommandError> {
        if !valid_name(name) {
            return Err(CommandError::InvalidName);
        }
        // More lines than any server has slots would only bloat the state.
        if !design.is_tidy() || design.parts().len() > 512 {
            return Err(CommandError::BadDesign);
        }
        match number {
            Some(number) => {
                let saved = self.designs.iter_mut().find(|d| d.number == number);
                let saved = saved.ok_or(CommandError::UnknownDesign)?;
                name.clone_into(&mut saved.name);
                saved.design.clone_from(design);
            }
            None => {
                if self.designs.len() >= MAX_DESIGNS {
                    return Err(CommandError::TooManyDesigns);
                }
                let number = self.next_number();
                self.designs.push(SavedDesign {
                    number,
                    name: name.to_owned(),
                    design: design.clone(),
                });
            }
        }
        Ok(())
    }

    pub(crate) fn delete(&mut self, number: u32) -> Result<(), CommandError> {
        let before = self.designs.len();
        self.designs.retain(|d| d.number != number);
        if self.designs.len() == before {
            return Err(CommandError::UnknownDesign);
        }
        Ok(())
    }

    /// Places an order for servers and returns what it costs.
    pub(crate) fn order(
        &mut self,
        registry: &Registry,
        (date, now): (Date, u64),
        name: &str,
        design: &Design,
        count: u8,
        reputation: Trust,
    ) -> Result<Money, CommandError> {
        if !valid_name(name) {
            return Err(CommandError::InvalidName);
        }
        if count == 0 {
            return Err(CommandError::NothingToDo);
        }
        if count > MAX_ORDER_COUNT || self.orders.len() >= MAX_ORDERS {
            return Err(CommandError::TooMuchAtOnce);
        }
        if !design.is_tidy() || !report(registry, design).complete() {
            return Err(CommandError::BadDesign);
        }
        if parts_of(design).any(|id| unavailable(registry, id, date).is_some()) {
            return Err(CommandError::NotSold);
        }
        for id in parts_of(design) {
            lock_error(registry, id, reputation)?;
        }
        let goods = Goods::Server(Box::new(design.clone()));
        self.place(registry, now, name, goods, count.into())
    }

    /// Saved designs of modular switches and routers, oldest first.
    pub fn net_designs(&self) -> &[SavedNetDesign] {
        &self.net_designs
    }

    /// Saves a new design of a modular device, or replaces one. It need not be
    /// finished to be saved.
    pub(crate) fn save_net(
        &mut self,
        number: Option<u32>,
        name: &str,
        design: &NetDesign,
    ) -> Result<(), CommandError> {
        if !valid_name(name) {
            return Err(CommandError::InvalidName);
        }
        if !design.build.is_tidy() {
            return Err(CommandError::BadDesign);
        }
        match number {
            Some(number) => {
                let saved = self.net_designs.iter_mut().find(|d| d.number == number);
                let saved = saved.ok_or(CommandError::UnknownDesign)?;
                name.clone_into(&mut saved.name);
                saved.design.clone_from(design);
            }
            None => {
                if self.net_designs.len() >= MAX_DESIGNS {
                    return Err(CommandError::TooManyDesigns);
                }
                let number = self.next_number();
                self.net_designs.push(SavedNetDesign {
                    number,
                    name: name.to_owned(),
                    design: design.clone(),
                });
            }
        }
        Ok(())
    }

    pub(crate) fn delete_net(&mut self, number: u32) -> Result<(), CommandError> {
        let before = self.net_designs.len();
        self.net_designs.retain(|d| d.number != number);
        if self.net_designs.len() == before {
            return Err(CommandError::UnknownDesign);
        }
        Ok(())
    }

    /// Places an order for modular switches or routers of one design.
    pub(crate) fn order_chassis(
        &mut self,
        registry: &Registry,
        (date, now): (Date, u64),
        design: &NetDesign,
        count: u8,
        reputation: Trust,
    ) -> Result<Money, CommandError> {
        if count == 0 {
            return Err(CommandError::NothingToDo);
        }
        if count > MAX_ORDER_COUNT || self.orders.len() >= MAX_ORDERS {
            return Err(CommandError::TooMuchAtOnce);
        }
        if !design.build.is_tidy() || !net_report(registry, design).complete() {
            return Err(CommandError::BadDesign);
        }
        let parts = || design.build.parts();
        if parts().any(|id| unavailable(registry, id, date).is_some()) {
            return Err(CommandError::NotSold);
        }
        for id in parts() {
            lock_error(registry, id, reputation)?;
        }
        let name = registry.name_of(&design.build.chassis).unwrap_or_default();
        let goods = Goods::Chassis(Box::new(design.clone()));
        self.place(registry, now, name, goods, count.into())
    }

    /// Places an order for ready-made parts.
    pub(crate) fn order_parts(
        &mut self,
        registry: &Registry,
        (date, now): (Date, u64),
        part: &Id,
        length_m: u16,
        count: u16,
        reputation: Trust,
    ) -> Result<Money, CommandError> {
        if count == 0 {
            return Err(CommandError::NothingToDo);
        }
        if count > MAX_PART_COUNT || self.orders.len() >= MAX_ORDERS {
            return Err(CommandError::TooMuchAtOnce);
        }
        check_part(registry, date, part, length_m)?;
        lock_error(registry, part, reputation)?;
        let name = registry.name_of(part).unwrap_or_default().to_owned();
        let goods = Goods::Part {
            part: part.clone(),
            length_m,
        };
        self.place(registry, now, &name, goods, count)
    }

    fn place(
        &mut self,
        registry: &Registry,
        now: u64,
        name: &str,
        goods: Goods,
        count: u16,
    ) -> Result<Money, CommandError> {
        let paid_each = self
            .goods_price(registry, &goods)
            .map(|p| self.with_rush(p))
            .ok_or(CommandError::UnknownItem)?;
        let arrives_tick = now.saturating_add(self.wait_for(registry, &goods, now));
        let number = self.next_number();
        self.orders.push(Order {
            number,
            name: name.to_owned(),
            lines: vec![Line {
                goods,
                count,
                paid_each,
            }],
            ordered_tick: now,
            arrives_tick,
            supplies: false,
            exempt: false,
            before_trees: false,
        });
        Ok(times(paid_each, count))
    }

    /// Orders parts that a job is short of. They join an order for supplies
    /// whose truck has not set out, if there is one.
    pub(crate) fn order_supplies(
        &mut self,
        registry: &Registry,
        (date, now): (Date, u64),
        wanted: &[(Goods, u16)],
    ) -> Result<Money, CommandError> {
        let mut cost = Money::ZERO;
        let mut lines = Vec::new();
        let mut arrives = now;
        for (goods, count) in wanted {
            if let Goods::Part { part, length_m } = goods {
                check_part(registry, date, part, *length_m)?;
            }
            let paid_each = self
                .goods_price(registry, goods)
                .ok_or(CommandError::UnknownItem)?;
            cost = cost.plus(times(paid_each, *count));
            let minutes = self.wait_for(registry, goods, now);
            arrives = arrives.max(now.saturating_add(minutes));
            lines.push(Line {
                goods: goods.clone(),
                count: *count,
                paid_each,
            });
        }
        let open = self
            .orders
            .iter_mut()
            .find(|o| o.supplies && o.name.is_empty() && !due_to_call(o, now));
        match open {
            Some(order) => {
                for line in lines {
                    let same = order
                        .lines
                        .iter_mut()
                        .find(|l| l.goods == line.goods && l.paid_each == line.paid_each);
                    match same {
                        Some(same) => same.count = same.count.saturating_add(line.count),
                        None => order.lines.push(line),
                    }
                }
                order.arrives_tick = order.arrives_tick.max(arrives);
            }
            None => {
                let number = self.next_number();
                self.orders.push(Order {
                    number,
                    name: String::new(),
                    lines,
                    ordered_tick: now,
                    arrives_tick: arrives,
                    supplies: true,
                    exempt: false,
                    before_trees: false,
                });
            }
        }
        Ok(cost)
    }

    /// Has a colocation client send their hardware, to arrive after
    /// `minutes`.
    pub(crate) fn ship_client(&mut self, now: u64, minutes: u64, name: &str, gear: &[ClientGear]) {
        let lines = gear
            .iter()
            .map(|&gear| Line {
                goods: Goods::Client(gear),
                count: 1,
                paid_each: Money::ZERO,
            })
            .collect();
        let number = self.next_number();
        self.orders.push(Order {
            number,
            name: name.to_owned(),
            lines,
            ordered_tick: now,
            arrives_tick: now.saturating_add(minutes),
            supplies: true,
            exempt: false,
            before_trees: false,
        });
    }

    /// Calls off a client's shipment that has not arrived.
    pub(crate) fn recall_client(&mut self, client: u32) {
        let theirs = |line: &Line| matches!(line.goods, Goods::Client(g) if g.client == client);
        self.orders
            .retain(|o| o.lines.is_empty() || !o.lines.iter().all(theirs));
    }

    /// Cancels an order and returns what had been paid for it.
    pub(crate) fn cancel(&mut self, number: u32) -> Result<Money, CommandError> {
        let found = self.orders.iter().position(|o| o.number == number);
        let index = found.ok_or(CommandError::UnknownOrder)?;
        if self.orders[index].supplies {
            return Err(CommandError::SupplyOrdersFixed);
        }
        Ok(self.orders.remove(index).paid())
    }

    /// Sends for the trucks of orders that are nearly due, and takes away
    /// those of cancelled orders.
    pub(crate) fn call_trucks(&self, now: u64, street: &mut Street) {
        street.retain(now, |truck| match truck.caller {
            Caller::Delivery(number) => {
                truck.leaving_tick.is_some() || self.orders.iter().any(|o| o.number == number)
            }
            Caller::Collection(number) => {
                truck.leaving_tick.is_some() || self.sales.iter().any(|s| s.number == number)
            }
            _ => true,
        });
        for order in self.orders.iter().filter(|o| due_to_call(o, now)) {
            street.call(Caller::Delivery(order.number));
        }
        for sale in self.sales.iter().filter(|s| collects_soon(s, now)) {
            street.call(Caller::Collection(sale.number));
        }
    }

    /// Hands over whatever has arrived, after the trucks have moved.
    pub(crate) fn step(&mut self, now: u64, street: &mut Street) -> Vec<Order> {
        for order in &mut self.orders {
            let caller = Caller::Delivery(order.number);
            let there = street.truck(caller).is_some_and(|t| t.space.is_some());
            if !there && due_to_call(order, now) {
                // Nothing is delivered before the truck has had the front spot.
                let left = CREW_ARRIVAL_MINUTES - street.progress(caller);
                let soonest = now + u64::from(left) + CARRY_MINUTES;
                order.arrives_tick = order.arrives_tick.max(soonest);
            }
        }
        let mut delivered = Vec::new();
        while let Some(index) = self.orders.iter().position(|o| o.arrives_tick <= now) {
            let order = self.orders.remove(index);
            street.leave(Caller::Delivery(order.number), now);
            delivered.push(order);
        }
        delivered
    }
}

/// Whether it is time for a buyer's truck to set out.
fn collects_soon(sale: &Sale, now: u64) -> bool {
    now + u64::from(CREW_ARRIVAL_MINUTES) + CARRY_MINUTES > sale.collects_tick
}

/// Whether it is time for an order's truck to set out.
fn due_to_call(order: &Order, now: u64) -> bool {
    now + u64::from(CREW_ARRIVAL_MINUTES) + CARRY_MINUTES > order.arrives_tick
}
