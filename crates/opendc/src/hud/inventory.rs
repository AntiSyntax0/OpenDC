//! The inventory: what the store holds and what is on its way to it.

use opendc_data::{Id, Registry};
use opendc_sim::campus::Caller;
use opendc_sim::plant::{Kind, Plant, SMALL_PER_UNIT, SaleItem, Stock};
use opendc_sim::server::{Goods, Order, Sale, report};
use opendc_sim::{Command, CommandError, GameState, MAX_SALE_ITEMS, Money};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::business::refusal;
use super::finder;
use super::servers::{self, TALL_ROW, action_button, row_colors, tall_row, words};
use super::{Action, Hud, Screen, World, text_area, wrapped};
use crate::catalog::money;
use crate::gear::{label, model};
use crate::strings::Strings;
use crate::tools::Tool;
use words::{duration, fill, name_of};

const BUTTON: i32 = 16;
const LIST_WIDTH: i32 = 292;
const LIST: WidgetId = WidgetId("inventory.list", 0);
const DETAILS: WidgetId = WidgetId("inventory.details", 0);

/// Which of the things are listed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    /// What is stood on the floor or hung on a wall.
    Racks,
    /// What is mounted in a rack.
    Devices,
    /// Cables, modules, breakers and spare drives.
    Parts,
    Coming,
}

impl Filter {
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::Racks,
        Self::Devices,
        Self::Parts,
        Self::Coming,
    ];

    fn key(self) -> &'static str {
        match self {
            Self::All => "ui.inventory.all",
            Self::Racks => "ui.inventory.racks",
            Self::Devices => "ui.inventory.devices",
            Self::Parts => "ui.inventory.parts",
            Self::Coming => "ui.inventory.coming",
        }
    }
}

/// A line of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    Gear(u32),
    Spare(Stock, u32),
    /// An order that has not arrived, by its number.
    Order(u32),
    /// Something sold that waits for its buyer, by the sale's number.
    Sale(u32),
}

impl Entry {
    /// Whether both are the same thing, however many there are of it.
    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Spare(a, _), Self::Spare(b, _)) => a == b,
            _ => self == other,
        }
    }
}

#[derive(Default)]
pub struct InventoryState {
    pub filter: Filter,
    pub chosen: Option<Entry>,
    /// A sale that has been asked for once, and wants asking again.
    pub confirm: Option<Vec<SaleItem>>,
}

/// What an order is called in a list.
pub fn order_name(strings: &Strings, registry: &Registry, order: &Order) -> String {
    let count = order.count().to_string();
    if !order.name.is_empty() {
        return format!("{count} \u{d7} {}", strings.data_name(&order.name));
    }
    match order.lines.as_slice() {
        [line] => match &line.goods {
            Goods::Part { part, .. } => format!("{count} \u{d7} {}", name_of(registry, part)),
            Goods::Chassis(design) => {
                format!(
                    "{count} \u{d7} {}",
                    name_of(registry, &design.build.chassis)
                )
            }
            Goods::Server(_) | Goods::Client(_) => count,
        },
        _ => strings.with("ui.servers.supplies", &count),
    }
}

/// How long until an order arrives, in words.
pub fn arrival(strings: &Strings, world: &World<'_>, order: &Order) -> String {
    let wait = duration(
        strings,
        order.arrives_tick.saturating_sub(world.game.tick()),
    );
    // Behind other trucks, the time can only be a lower bound.
    let waiting = world
        .game
        .street()
        .is_waiting(Caller::Delivery(order.number));
    let key = if waiting {
        "ui.servers.in_line"
    } else {
        "ui.servers.arrives"
    };
    strings.with(key, &wait)
}

/// A part's name, with its length if it is cable.
fn stock_name(registry: &Registry, part: &Id, length_m: u16) -> String {
    let name = name_of(registry, part);
    if length_m > 0 {
        format!("{name}, {}", crate::locale::metres(u64::from(length_m)))
    } else {
        name.to_owned()
    }
}

/// What an order holds, a line for each thing.
pub fn order_lines(strings: &Strings, registry: &Registry, order: &Order) -> Vec<String> {
    order
        .lines
        .iter()
        .map(|line| {
            let name = match &line.goods {
                Goods::Part { part, length_m } => stock_name(registry, part, *length_m),
                Goods::Chassis(design) => name_of(registry, &design.build.chassis).to_owned(),
                Goods::Server(_) | Goods::Client(_) => strings.data_name(&order.name).to_owned(),
            };
            format!("{} \u{d7} {name}", line.count)
        })
        .collect()
}

/// What there is under a filter: equipment, newest first, then loose parts,
/// then what is on its way.
pub fn entries(world: &World<'_>, filter: Filter) -> Vec<Entry> {
    use Filter as F;
    let plant = world.game.plant();
    let mut gear: Vec<(u32, bool)> = plant
        .stored()
        .map(|(id, g)| {
            let stands = matches!(
                g.kind,
                Kind::Rack(_) | Kind::Panel(_) | Kind::Unit(_) | Kind::Cooler(_)
            );
            (id, stands)
        })
        .collect();
    gear.reverse();
    let gear = gear
        .into_iter()
        .filter(|&(_, stands)| match filter {
            F::All => true,
            F::Racks => stands,
            F::Devices => !stands,
            F::Parts | F::Coming => false,
        })
        .map(|(id, _)| Entry::Gear(id));
    let spares = plant
        .spares()
        .filter(|_| matches!(filter, F::All | F::Parts))
        .map(|(stock, count)| Entry::Spare(stock.clone(), count));
    let orders = world
        .game
        .shop()
        .orders()
        .iter()
        .filter(|_| matches!(filter, F::All | F::Coming))
        .map(|o| Entry::Order(o.number));
    let sales = world
        .game
        .shop()
        .sales()
        .iter()
        .filter(|_| matches!(filter, F::All | F::Coming))
        .map(|s| Entry::Sale(s.number));
    gear.chain(spares).chain(orders).chain(sales).collect()
}

impl Hud {
    /// Rush delivery, from the Engineer level of chores.
    fn rush_button(
        &self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        row: Rect,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let rush = world.game.shop().rush();
        let key = if rush {
            "ui.inventory.rush_on"
        } else {
            "ui.inventory.rush_off"
        };
        let command = Command::SetRush { rush: !rush };
        let error = refusal(world, &command);
        let tip = match error {
            Some(_) => strings.get("ui.inventory.rush_level"),
            None => strings.get("ui.inventory.rush_tip"),
        };
        let id = WidgetId("inventory.rush", 0);
        if action_button(pass, id, row, &strings.get(key), error.is_none(), &tip) {
            actions.push(Action::Issue(command));
        }
    }

    /// How many of a spare the store keeps, from the Engineer level of chores.
    fn keep_buttons(
        &self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        part: &opendc_data::Id,
        row: Rect,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let least = world
            .game
            .business()
            .spare_floors()
            .find(|(p, _)| *p == part)
            .map_or(0, |(_, n)| n);
        let third = (row.w - 4) / 3;
        let text = strings.with("ui.inventory.keep", &least.to_string());
        pass.text(row.x + third + 8, row.y + 4, &text, theme::TEXT);
        let tip = strings.get("ui.inventory.keep_tip");
        for (i, (label, next)) in [("-", least.saturating_sub(1)), ("+", least + 1)]
            .into_iter()
            .enumerate()
        {
            let command = Command::SetSpareFloor {
                part: part.clone(),
                least: next,
            };
            let error = refusal(world, &command);
            let at = if i == 0 { row.x } else { row.right() - third };
            let rect = Rect::new(at, row.y, third, row.h);
            let id = WidgetId("inventory.keep", i as u32);
            let hint = error.map_or_else(|| tip.clone(), |e| strings.get(e.key()));
            if action_button(pass, id, rect, label, error.is_none(), &hint) {
                actions.push(Action::Issue(command));
            }
        }
    }

    pub(super) fn inventory_window(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        actions: &mut Vec<Action>,
    ) {
        let title = self.strings.get("ui.window.inventory");
        let area = pass.window(Screen::Inventory.id(), &title, theme::TITLE_BROWN);
        let strings = &self.strings;
        let (registry, game) = (world.registry, world.game);
        let plant = game.plant();

        for (i, filter) in Filter::ALL.into_iter().enumerate() {
            let rect = Rect::new(area.x + 112 * i as i32, area.y, 110, BUTTON);
            let on = self.inventory.filter == filter;
            let text = strings.get(filter.key());
            let id = WidgetId("inventory.filter", i as u32);
            if pass.button(id, rect, &text, on, "") && !on {
                self.inventory.filter = filter;
                pass.scroll_to_top(LIST);
            }
        }

        // How full the store is. What is on order has room kept for it.
        let capacity = plant.store_capacity(registry, game.campus());
        let used = plant.store_used(registry, game.shop());
        let here = plant.stored_room(registry);
        let y = area.y + BUTTON + 4;
        let text = fill(
            strings,
            "ui.inventory.room",
            &[
                &used.to_string(),
                &capacity.to_string(),
                &used.saturating_sub(here).to_string(),
            ],
        );
        let full = used >= capacity;
        let color = if full { theme::WARNING } else { theme::HEADING };
        pass.text(area.x + 3, y + 1, &text, color);
        let bar = Rect::new(area.right() - 180, y, 180, 9);
        pass.fill(bar, theme::OUTLINE);
        let inside = Rect::new(bar.x + 1, bar.y + 1, bar.w - 2, bar.h - 2);
        pass.fill(inside, theme::WELL);
        let width = |units: u32| {
            let wide = u64::from(units.min(capacity)) * inside.w as u64;
            (wide / u64::from(capacity.max(1))) as i32
        };
        // The part that is only kept for deliveries is paler.
        pass.fill(
            Rect::new(inside.x, inside.y, width(used), inside.h),
            theme::TEXT_SOFT,
        );
        let filled = if full { theme::WARNING } else { theme::MONEY };
        pass.fill(Rect::new(inside.x, inside.y, width(here), inside.h), filled);

        let top = y + 13;
        let list = Rect::new(area.x, top, LIST_WIDTH, area.bottom() - top - BUTTON - 3);
        let found = entries(world, self.inventory.filter);
        let cards: Vec<finder::Card> = found
            .iter()
            .map(|entry| {
                let (name, words) = match entry {
                    Entry::Gear(id) => plant.item(*id).map_or_else(Default::default, |item| {
                        (label(strings, item), model(registry, item).to_owned())
                    }),
                    Entry::Spare(stock, _) => (
                        stock_name(registry, &stock.part, stock.length_m),
                        strings.get("ui.servers.spare"),
                    ),
                    Entry::Order(number) => game
                        .shop()
                        .orders()
                        .iter()
                        .find(|o| o.number == *number)
                        .map_or_else(Default::default, |order| {
                            let name = order_name(strings, registry, order);
                            (name, order_lines(strings, registry, order).join(" "))
                        }),
                    Entry::Sale(number) => {
                        find_sale(game, *number).map_or_else(Default::default, |sale| {
                            let name = sale_name(strings, sale);
                            (name, sale_lines(registry, sale).join(" "))
                        })
                    }
                };
                finder::Card {
                    name,
                    words,
                    ..finder::Card::default()
                }
            })
            .collect();
        let bar = finder::Bar {
            filters: &[],
            sorts: &[
                finder::sort(strings, "listed", finder::By::Given),
                finder::sort(strings, "name", finder::By::Name),
            ],
        };
        let searched = finder::find(
            pass,
            strings,
            &mut self.finds,
            "inventory",
            "inventory.find",
            list,
            &bar,
            &cards,
        );
        let (shown, list) = (searched.shown, searched.rest);
        let mut chosen = self
            .inventory
            .chosen
            .as_ref()
            .and_then(|c| found.iter().position(|e| e.same(c)))
            .unwrap_or(0);
        if searched.changed {
            pass.scroll_to_top(LIST);
            let kept = finder::keep(chosen, shown.iter().copied());
            if kept != chosen {
                chosen = kept;
                self.inventory.chosen = Some(found[kept].clone());
                pass.scroll_to_top(DETAILS);
            }
        }
        let marked = shown.iter().position(|&i| i == chosen);
        let clicked = pass.list(
            LIST,
            list,
            TALL_ROW,
            shown.len(),
            Some(marked.unwrap_or(usize::MAX)),
            |pass, i, row, _| {
                let i = shown[i];
                let colors = row_colors(i == chosen);
                match &found[i] {
                    Entry::Gear(id) => {
                        let Some(item) = plant.item(*id) else {
                            return;
                        };
                        let name = label(strings, item);
                        tall_row(pass, row, colors, [&name, ""], model(registry, item));
                    }
                    Entry::Spare(stock, count) => {
                        let name = stock_name(registry, &stock.part, stock.length_m);
                        let name = format!("{count} \u{d7} {name}");
                        let under = strings.get("ui.servers.spare");
                        tall_row(pass, row, colors, [&name, ""], &under);
                    }
                    Entry::Order(number) => {
                        let order = game.shop().orders().iter().find(|o| o.number == *number);
                        let Some(order) = order else {
                            return;
                        };
                        let name = order_name(strings, registry, order);
                        let under = arrival(strings, world, order);
                        tall_row(pass, row, colors, [&name, ""], &under);
                    }
                    Entry::Sale(number) => {
                        let Some(sale) = find_sale(game, *number) else {
                            return;
                        };
                        let name = sale_name(strings, sale);
                        let under = collection(strings, world, sale);
                        tall_row(pass, row, colors, [&name, ""], &under);
                    }
                }
            },
        );
        if shown.is_empty() && !found.is_empty() {
            finder::nothing(pass, strings, list);
        }
        let clicked = clicked.map(|i| shown[i]);
        let at = clicked.unwrap_or(chosen);
        if let Some(index) = clicked {
            self.inventory.chosen = Some(found[index].clone());
            self.inventory.confirm = None;
            pass.scroll_to_top(DETAILS);
        }

        // The ways to get more, and more room for it.
        let foot = list.bottom() + 3;
        let half = (LIST_WIDTH - 2) / 2;
        let buy = Rect::new(area.x, foot, half, BUTTON);
        let text = strings.get("ui.inventory.buy");
        if pass.button(WidgetId("inventory.buy", 0), buy, &text, false, "") {
            self.servers.tab = servers::Tab::Parts;
            actions.push(Action::Open(Screen::Servers));
        }
        let strings = &self.strings;
        let shelves = Rect::new(buy.right() + 2, foot, half, BUTTON);
        let text = strings.get("ui.inventory.shelving");
        let tip = strings.get("ui.inventory.shelving_tip");
        if pass.button(
            WidgetId("inventory.shelving", 0),
            shelves,
            &text,
            false,
            &tip,
        ) {
            actions.push(Action::Open(Screen::Build));
        }

        let x = list.right() + 4;
        let side = Rect::new(x, top, area.right() - x, area.bottom() - top);
        // Under the details, a row to sell with and one for the rest.
        // The row for what to keep in the store is only there for a spare.
        let keeping = matches!(found.get(at), Some(Entry::Spare(..)));
        let extra = if keeping {
            2 * (BUTTON + 3)
        } else {
            BUTTON + 3
        };
        let details = Rect::new(side.x, side.y, side.w, side.h - 2 * (BUTTON + 3) - extra);
        let rush_row = Rect::new(side.x, details.bottom() + 3, side.w, BUTTON);
        let keep_row = Rect::new(side.x, rush_row.bottom() + 3, side.w, BUTTON);
        let selling = Rect::new(side.x, details.bottom() + extra + 3, side.w, BUTTON);
        let button = Rect::new(side.x, selling.bottom() + 3, side.w, BUTTON);
        self.rush_button(pass, world, rush_row, actions);
        if let Some(Entry::Spare(stock, _)) = found.get(at) {
            self.keep_buttons(pass, world, &stock.part, keep_row, actions);
        }
        let Some(entry) = found.get(at) else {
            let key = match self.inventory.filter {
                Filter::Coming => "ui.servers.no_orders",
                _ => "ui.servers.store_empty",
            };
            super::wrapped_text(pass, side, &strings.get(key));
            return;
        };

        let mut rows = Vec::new();
        match entry {
            Entry::Gear(id) => {
                let Some(item) = plant.item(*id) else {
                    return;
                };
                let name = label(strings, item);
                wrapped(pass, details, &name, theme::HEADING, &mut rows);
                wrapped(pass, details, model(registry, item), theme::TEXT, &mut rows);
                rows.push((String::new(), theme::TEXT));
                match &item.kind {
                    Kind::Server { design, .. } => {
                        for (part, count) in servers::parts_list(registry, design) {
                            let line = format!("{count} \u{d7} {}", name_of(registry, &part));
                            wrapped(pass, details, &line, theme::TEXT, &mut rows);
                        }
                        rows.push((String::new(), theme::TEXT));
                        for line in words::figures(strings, &report(registry, design).figures) {
                            wrapped(pass, details, &line, theme::TEXT_SOFT, &mut rows);
                        }
                    }
                    kind => {
                        if let Some(about) = kind.part().and_then(|p| self.parts.get(p)) {
                            if !about.description.is_empty() {
                                let text = &about.description;
                                wrapped(pass, details, text, theme::TEXT_SOFT, &mut rows);
                                rows.push((String::new(), theme::TEXT));
                            }
                            for (name, value) in &about.details {
                                let line = format!("{name}: {value}");
                                wrapped(pass, details, &line, theme::TEXT, &mut rows);
                            }
                        }
                    }
                }
            }
            Entry::Spare(stock, count) => {
                let name = stock_name(registry, &stock.part, stock.length_m);
                wrapped(pass, details, &name, theme::HEADING, &mut rows);
                let text = fill(
                    strings,
                    "ui.inventory.on_hand",
                    &[&count.to_string(), &SMALL_PER_UNIT.to_string()],
                );
                wrapped(pass, details, &text, theme::TEXT, &mut rows);
                if let Some(about) = self.parts.get(&stock.part) {
                    rows.push((String::new(), theme::TEXT));
                    if !about.description.is_empty() {
                        let text = &about.description;
                        wrapped(pass, details, text, theme::TEXT_SOFT, &mut rows);
                    }
                    wrapped(pass, details, &about.from, theme::TEXT_SOFT, &mut rows);
                }
            }
            Entry::Order(number) => {
                let order = game.shop().orders().iter().find(|o| o.number == *number);
                let Some(order) = order else {
                    return;
                };
                let name = order_name(strings, registry, order);
                wrapped(pass, details, &name, theme::HEADING, &mut rows);
                let when = arrival(strings, world, order);
                wrapped(pass, details, &when, theme::TEXT, &mut rows);
                let paid = strings.with("ui.inventory.paid", &money(order.paid()));
                wrapped(pass, details, &paid, theme::MONEY, &mut rows);
                rows.push((String::new(), theme::TEXT));
                for line in order_lines(strings, registry, order) {
                    wrapped(pass, details, &line, theme::TEXT, &mut rows);
                }
            }
            Entry::Sale(number) => {
                let Some(sale) = find_sale(game, *number) else {
                    return;
                };
                let name = sale_name(strings, sale);
                wrapped(pass, details, &name, theme::HEADING, &mut rows);
                let when = collection(strings, world, sale);
                wrapped(pass, details, &when, theme::TEXT, &mut rows);
                let offered = strings.with("ui.inventory.offered", &money(sale.quoted()));
                wrapped(pass, details, &offered, theme::MONEY, &mut rows);
                let about = strings.get("ui.inventory.pays_on_collecting");
                wrapped(pass, details, &about, theme::TEXT_SOFT, &mut rows);
                rows.push((String::new(), theme::TEXT));
                for line in sale_lines(registry, sale) {
                    wrapped(pass, details, &line, theme::TEXT, &mut rows);
                }
            }
        }
        text_area(pass, DETAILS, details, &rows);
        let confirm = &mut self.inventory.confirm;
        sell_buttons(pass, strings, world, entry, selling, confirm, actions);

        // What can be done with it.
        if let Entry::Spare(stock, _) = entry
            && registry.drive.contains_key(&stock.part)
        {
            let text = strings.get("ui.drives.button");
            let tip = strings.get("ui.drives.button_tip");
            if action_button(
                pass,
                WidgetId("inventory.act", 1),
                button,
                &text,
                true,
                &tip,
            ) {
                actions.push(Action::ShowDrives(None));
            }
        }
        match entry {
            Entry::Gear(id) => {
                let Some(item) = plant.item(*id) else {
                    return;
                };
                let wall = match item.kind {
                    Kind::Rack(_) | Kind::Unit(_) => Some(false),
                    Kind::Panel(_) => Some(true),
                    Kind::Cooler(_) => {
                        Plant::cooler_of(world.registry, item).map(|u| u.role.hangs())
                    }
                    _ => None,
                };
                let widget = WidgetId("inventory.act", 0);
                match wall {
                    Some(wall) => {
                        let text = strings.with("ui.servers.place", &label(strings, item));
                        if action_button(pass, widget, button, &text, true, "") {
                            let tool = Tool::Place { gear: *id, wall };
                            actions.push(Action::PickTool(Some(tool)));
                            actions.push(Action::Close(Screen::Inventory));
                        }
                    }
                    None => {
                        let text = strings.get("ui.inventory.mount");
                        let tip = strings.get("ui.servers.mount_hint");
                        if action_button(pass, widget, button, &text, true, &tip) {
                            actions.push(Action::Open(Screen::Rack));
                        }
                    }
                }
            }
            Entry::Spare(..) | Entry::Sale(_) => {}
            Entry::Order(number) => {
                let order = game.shop().orders().iter().find(|o| o.number == *number);
                match order {
                    // Parts that a job sent for come whatever happens.
                    Some(order) if order.supplies => {
                        let note = strings.get("ui.servers.supplies_stay");
                        let note = pass.font().fit(&note, button.w - 6);
                        pass.text(button.x + 3, button.y + 4, &note, theme::TEXT_SOFT);
                    }
                    Some(order) => {
                        let text = strings.with("ui.servers.cancel", &money(order.paid()));
                        let widget = WidgetId("inventory.act", 1);
                        if pass.button(widget, button, &text, false, "") {
                            actions.push(Action::Issue(Command::CancelOrder { number: *number }));
                        }
                    }
                    None => {}
                }
            }
        }
    }
}

fn find_sale(game: &GameState, number: u32) -> Option<&Sale> {
    game.shop().sales().iter().find(|s| s.number == number)
}

fn sale_name(strings: &Strings, sale: &Sale) -> String {
    strings.with("ui.inventory.sold_name", &sale.count().to_string())
}

/// How long until a buyer collects, in words.
fn collection(strings: &Strings, world: &World<'_>, sale: &Sale) -> String {
    let wait = duration(
        strings,
        sale.collects_tick.saturating_sub(world.game.tick()),
    );
    strings.with("ui.inventory.collected_in", &wait)
}

/// What a sale holds, a line for each thing.
fn sale_lines(registry: &Registry, sale: &Sale) -> Vec<String> {
    sale.lines
        .iter()
        .map(|line| {
            let name = match &line.goods {
                Goods::Part { part, .. } => name_of(registry, part),
                Goods::Chassis(design) => name_of(registry, &design.build.chassis),
                Goods::Server(_) | Goods::Client(_) => &line.name,
            };
            format!("{} \u{d7} {name}: {}", line.count, money(line.quoted))
        })
        .collect()
}

/// What can be sold of an entry: one of it, and where there are several, all
/// of them. A buyer is offered the most worn drive first.
pub fn offers(world: &World<'_>, entry: &Entry) -> Vec<(&'static str, Vec<SaleItem>)> {
    let (registry, game) = (world.registry, world.game);
    match entry {
        &Entry::Gear(id) => vec![("ui.inventory.sell", vec![SaleItem::Gear(id)])],
        Entry::Spare(stock, count) => {
            let part = &stock.part;
            let (one, all) = if registry.drive.contains_key(part) {
                let spares = game.plant().spare_drives(part).len() as u32;
                let worth = |index: u32| {
                    let part = part.clone();
                    game.sale_quote(registry, &SaleItem::Drive { part, index })
                        .unwrap_or(Money::ZERO)
                };
                let least = (0..spares).min_by_key(|&i| worth(i)).unwrap_or(0);
                let drive = |index| SaleItem::Drive {
                    part: part.clone(),
                    index,
                };
                // From the last, so that the rest keep their places.
                let all = (0..spares).rev().take(MAX_SALE_ITEMS).map(drive);
                (vec![drive(least)], all.collect())
            } else {
                let spare = |count| SaleItem::Spare {
                    part: part.clone(),
                    count,
                };
                let all = u16::try_from(*count).unwrap_or(u16::MAX);
                (vec![spare(1)], vec![spare(all)])
            };
            let mut found = vec![("ui.inventory.sell_one", one)];
            if *count > 1 {
                found.push(("ui.inventory.sell_all", all));
            }
            found
        }
        Entry::Order(_) | Entry::Sale(_) => Vec::new(),
    }
}

/// What the offered things would fetch together.
fn offered(world: &World<'_>, items: &[SaleItem]) -> Result<Money, CommandError> {
    items.iter().try_fold(Money::ZERO, |sum, item| {
        Ok(sum.plus(world.game.sale_quote(world.registry, item)?))
    })
}

/// The buttons that sell. A sale cannot be taken back, so each is pressed
/// twice.
fn sell_buttons(
    pass: &mut Pass<'_>,
    strings: &Strings,
    world: &World<'_>,
    entry: &Entry,
    row: Rect,
    confirm: &mut Option<Vec<SaleItem>>,
    actions: &mut Vec<Action>,
) {
    let found = offers(world, entry);
    if found.is_empty() {
        return;
    }
    let width = (row.w - 2 * (found.len() as i32 - 1)) / found.len() as i32;
    for (i, (key, items)) in found.into_iter().enumerate() {
        let rect = Rect::new(row.x + i as i32 * (width + 2), row.y, width, row.h);
        let id = WidgetId("inventory.sell", i as u32);
        match offered(world, &items) {
            Ok(worth) => {
                let asked = confirm.as_ref() == Some(&items);
                let key = if asked { "ui.inventory.sell_sure" } else { key };
                let text = strings.with(key, &money(worth));
                let tip = strings.get("ui.inventory.sell_tip");
                if pass.button(id, rect, &text, asked, &tip) {
                    if asked {
                        *confirm = None;
                        actions.push(Action::Issue(Command::Sell { items }));
                    } else {
                        *confirm = Some(items);
                    }
                }
            }
            Err(error) => {
                let text = strings.get("ui.inventory.cannot_sell");
                action_button(pass, id, rect, &text, false, &strings.get(error.key()));
            }
        }
    }
}

#[cfg(test)]
mod tests;
