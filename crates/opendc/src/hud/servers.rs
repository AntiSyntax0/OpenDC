//! The servers window: designs, the builder and orders.

mod board;
mod builder;
mod parts;
pub mod words;

#[cfg(test)]
mod tests;

use opendc_data::{Id, Registry};
use opendc_render::Rgba;
use opendc_sim::server::{
    ArraySetup, Design, MAX_ORDER_COUNT, delivery_minutes, report, trusted_with, unavailable,
};
use opendc_sim::{Command, MAX_NAME_CHARS, Money};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::finder;
use super::shelf;
use super::{Action, Hud, Screen, World, inventory, text_area, wrapped};
use crate::catalog::money;
use crate::strings::Strings;
use builder::Builder;
use words::{duration, name_of, say};

const BUTTON: i32 = 16;
pub const TALL_ROW: i32 = 22;
const LIST_WIDTH: i32 = 220;
const DESIGNS: WidgetId = WidgetId("servers.designs", 0);
const DETAILS: WidgetId = WidgetId("servers.details", 0);
const ORDERS: WidgetId = WidgetId("servers.orders", 0);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Designs,
    Builder,
    Parts,
    Orders,
}

/// A line of the list of designs.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    Saved(u32),
    /// A ready-made design from a mod.
    Preset(Id),
}

/// Something that would throw away unsaved work, waiting to be asked twice.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Replace {
    New,
    Open(Entry),
}

impl ServersState {
    /// Turns to ordering parts of one kind.
    pub fn show_parts(&mut self, kind: &str) {
        self.tab = Tab::Parts;
        self.parts.show(kind);
    }
}

#[derive(Default)]
pub struct ServersState {
    pub tab: Tab,
    chosen: Option<Entry>,
    /// How many to order, less one.
    extra: u8,
    parts: parts::PartsState,
    builder: Option<Builder>,
    /// The chosen order, by its number.
    order: Option<u32>,
    armed: Option<Replace>,
}

impl ServersState {
    /// The name and design in the builder, if there is one.
    pub fn in_builder(&self) -> Option<(String, Design)> {
        let builder = self.builder.as_ref()?;
        Some((builder.name.clone(), builder.design.clone()?))
    }

    /// Changes the arrays of the design in the builder.
    pub fn set_arrays(&mut self, arrays: Vec<ArraySetup>) {
        if let Some(design) = self.builder.as_mut().and_then(|b| b.design.as_mut()) {
            design.arrays = arrays;
        }
    }
}

/// `wanted`, or if a saved design has that name, the first of `wanted 2`,
/// `wanted 3` and so on that is free. Always short enough to be a name.
fn unused_name(world: &World<'_>, wanted: &str) -> String {
    let taken = |name: &str| world.game.shop().designs().iter().any(|d| d.name == name);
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
        .find(|name| !taken(name))
        .expect("there are only so many designs")
}

/// The ready-made designs that can be built with the parts there are.
fn presets(registry: &Registry) -> Vec<(Id, Design)> {
    registry
        .server_design
        .iter()
        .filter_map(|(id, e)| Some((id.clone(), Design::from_preset(registry, &e.spec).ok()?)))
        .collect()
}

/// A button that may be out of use for now. Returns whether it was clicked
/// while in use.
pub fn action_button(
    pass: &mut Pass<'_>,
    id: WidgetId,
    rect: Rect,
    label: &str,
    enabled: bool,
    tooltip: &str,
) -> bool {
    if enabled {
        return pass.button(id, rect, label, false, tooltip);
    }
    pass.region(id, rect, tooltip);
    pass.bevel(rect, theme::FACE, true);
    let label = pass.font().fit(label, rect.w - 4);
    let x = rect.x + (rect.w - pass.font().width(&label)) / 2;
    pass.text(x, rect.y + (rect.h - 7) / 2, &label, theme::DARK);
    false
}

/// One row of a list, with a name and a line under it.
pub fn tall_row(pass: &mut Pass<'_>, row: Rect, colors: [Rgba; 2], top: [&str; 2], under: &str) {
    locked_row(pass, row, colors, top, under, false);
}

/// A tall row, with a padlock before its right-hand text if it is `locked`.
fn locked_row(
    pass: &mut Pass<'_>,
    row: Rect,
    colors: [Rgba; 2],
    top: [&str; 2],
    under: &str,
    locked: bool,
) {
    let [name, right] = top;
    let right_width = pass.font().width(right);
    let mut room = row.w - right_width - 12;
    if locked {
        room -= shelf::LOCK_ROOM;
        let x = row.right() - right_width - 3 - shelf::LOCK_ROOM;
        shelf::padlock(pass, x, row.y + 2, colors[0]);
    }
    let name = pass.font().fit(name, room);
    pass.text(row.x + 3, row.y + 3, &name, colors[0]);
    pass.text(row.right() - right_width - 3, row.y + 3, right, colors[0]);
    let under = pass.font().fit(under, row.w - 6);
    pass.text(row.x + 3, row.y + 13, &under, colors[1]);
}

pub fn row_colors(selected: bool) -> [Rgba; 2] {
    if selected {
        [theme::TEXT_LIGHT; 2]
    } else {
        [theme::TEXT, theme::TEXT_SOFT]
    }
}

/// A design's parts, counted, in the order they sit in the server.
pub(super) fn parts_list(registry: &Registry, design: &Design) -> Vec<(Id, u32)> {
    let mut found: Vec<(Id, u32)> = vec![(design.chassis.clone(), 1), (design.board.clone(), 1)];
    for fit in design.parts() {
        match found.iter_mut().find(|(id, _)| *id == fit.part) {
            Some((_, count)) => *count += 1,
            None => found.push((fit.part.clone(), 1)),
        }
    }
    found.retain(|(id, _)| registry.name_of(id).is_some());
    found
}

fn price_of(world: &World<'_>, design: &Design) -> String {
    let price = world.game.shop().price(world.registry, design);
    price.map_or_else(|| "?".to_owned(), money)
}

/// Why a design cannot be ordered, if it cannot.
fn blocked(
    world: &World<'_>,
    strings: &Strings,
    name: &str,
    design: &Design,
    count: u8,
) -> Option<String> {
    let found = report(world.registry, design);
    let problem = found.faults.first().map(|f| &f.reason);
    if let Some(reason) = problem.or(found.missing.first()) {
        return Some(say(strings, reason));
    }
    let parts = parts_list(world.registry, design);
    let unsold = parts.iter().find_map(|(id, _)| {
        let reason = not_sold(strings, world, id)?;
        let name = name_of(world.registry, id);
        Some(format!("{name}: {reason}"))
    });
    if unsold.is_some() {
        return unsold;
    }
    let command = Command::OrderServers {
        name: name.to_owned(),
        design: design.clone(),
        count,
    };
    let error = world.game.quote(world.registry, &command).error?;
    Some(strings.get(error.key()))
}

/// Why suppliers will not sell a part today, if they will not.
fn not_sold(strings: &Strings, world: &World<'_>, id: &Id) -> Option<String> {
    if let Some(reason) = unavailable(world.registry, id, world.game.date()) {
        return Some(say(strings, &reason));
    }
    let reputation = world.game.business().unlock_reputation();
    if trusted_with(world.registry, id, reputation) {
        return None;
    }
    let needed = world.registry.listing(id).map_or(0, |l| l.reputation);
    Some(words::fill(
        strings,
        "ui.servers.needs_reputation",
        &[
            &crate::strings::standing(strings, needed),
            &crate::strings::standing(strings, reputation),
        ],
    ))
}

impl Hud {
    /// Drops what refers to the game that has ended.
    /// Forgets what the windows have picked out, as when the map changes to
    /// another that numbers its equipment its own way.
    pub fn forget_selections(&mut self) {
        self.inventory = Default::default();
        self.racks = super::rack::RackState::default();
        self.bulk = Default::default();
        self.power = super::power::PowerState::default();
        self.arrays = Default::default();
        self.drives = Default::default();
        self.netbuild = Default::default();
        self.shown_link = None;
    }

    pub fn forget_game(&mut self) {
        self.forget_blueprint_work();
        self.servers = ServersState::default();
        self.inventory = Default::default();
        self.racks = super::rack::RackState::default();
        self.bulk = Default::default();
        self.power = super::power::PowerState::default();
        self.arrays = Default::default();
        self.drives = Default::default();
        self.netbuild = Default::default();
        self.business = super::business::BusinessState::default();
        self.shown_link = None;
        self.tutorial = Default::default();
        self.plans = Default::default();
    }

    /// Opens the builder on one of the ready-made designs.
    pub fn build_preset(&mut self, registry: &Registry, id: &Id) -> bool {
        let Some(entry) = registry.server_design.get(id) else {
            return false;
        };
        let Ok(design) = Design::from_preset(registry, &entry.spec) else {
            return false;
        };
        self.servers.builder = Some(Builder::editing(None, entry.name.clone(), design));
        self.servers.tab = Tab::Builder;
        true
    }

    pub(super) fn servers_window(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        actions: &mut Vec<Action>,
    ) {
        let title = self.strings.get("ui.window.servers");
        let area = pass.window(Screen::Servers.id(), &title, theme::TITLE_BROWN);

        if let Some(builder) = &mut self.servers.builder {
            builder.follow(world.game.shop());
        }
        let waiting: u32 = world.game.shop().orders().iter().map(|o| o.count()).sum();
        let tabs = [
            (Tab::Designs, self.strings.get("ui.servers.designs")),
            (Tab::Builder, self.strings.get("ui.servers.builder")),
            (Tab::Parts, self.strings.get("ui.servers.parts")),
            (
                Tab::Orders,
                self.strings.with("ui.servers.orders", &waiting.to_string()),
            ),
        ];
        for (i, (tab, label)) in tabs.into_iter().enumerate() {
            let rect = Rect::new(area.x + 82 * i as i32, area.y, 80, BUTTON);
            let on = self.servers.tab == tab;
            if pass.button(WidgetId("servers.tab", i as u32), rect, &label, on, "") && !on {
                self.servers.tab = tab;
                self.servers.armed = None;
            }
        }

        let below = Rect::new(area.x, area.y + 19, area.w, area.h - 19);
        // What follows the tabs on their line.
        let beside = Rect::new(area.x + 332, area.y, area.w - 332, BUTTON);
        match self.servers.tab {
            Tab::Designs => self.designs_tab(pass, world, below, actions),
            Tab::Builder => self.builder_tab(pass, world, below, beside, actions),
            Tab::Parts => self.parts_tab(pass, world, below, actions),
            Tab::Orders => self.orders_tab(pass, world, below, actions),
        }
    }

    /// Starts the builder on a new or existing design. Unsaved work is only
    /// thrown away when asked twice.
    fn replace_builder(&mut self, world: &World<'_>, wanted: Replace) {
        let unsaved = self.servers.builder.as_ref().is_some_and(Builder::unsaved);
        if unsaved && self.servers.armed.as_ref() != Some(&wanted) {
            self.servers.armed = Some(wanted);
            return;
        }
        self.servers.armed = None;
        let builder = match &wanted {
            Replace::New => Some(Builder::default()),
            Replace::Open(Entry::Saved(number)) => world
                .game
                .shop()
                .design(*number)
                .map(|d| Builder::editing(Some(d.number), d.name.clone(), d.design.clone())),
            Replace::Open(Entry::Preset(id)) => {
                let found = presets(world.registry).into_iter().find(|p| p.0 == *id);
                found.map(|(id, design)| {
                    let name = unused_name(world, name_of(world.registry, &id));
                    Builder::editing(None, name, design)
                })
            }
        };
        if let Some(builder) = builder {
            self.servers.builder = Some(builder);
            self.servers.tab = Tab::Builder;
        }
    }

    fn designs_tab(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        actions: &mut Vec<Action>,
    ) {
        let registry = world.registry;
        let shop = world.game.shop();
        let presets = presets(registry);
        let saved = shop.designs().iter().map(|d| {
            let entry = Entry::Saved(d.number);
            (entry, d.name.clone(), d.design.clone())
        });
        let ready = presets.iter().map(|(id, design)| {
            let name = name_of(registry, id).to_owned();
            (Entry::Preset(id.clone()), name, design.clone())
        });
        let entries: Vec<(Entry, String, Design)> = saved.chain(ready).collect();

        let list = Rect::new(area.x, area.y, LIST_WIDTH, area.h - BUTTON - 3);
        let half = (LIST_WIDTH - 3) / 2;
        let new = Rect::new(area.x, list.bottom() + 3, half, BUTTON);
        let network = Rect::new(new.right() + 3, new.y, LIST_WIDTH - half - 3, BUTTON);
        let text = self.strings.get("ui.servers.network");
        let tip = self.strings.get("ui.servers.network_tip");
        if pass.button(WidgetId("servers.network", 0), network, &text, false, &tip) {
            self.netbuild.show(None);
            actions.push(Action::Open(Screen::NetBuild));
        }
        let label = if self.servers.armed == Some(Replace::New) {
            self.strings.get("ui.servers.discard")
        } else {
            self.strings.get("ui.servers.new")
        };
        if pass.button(WidgetId("servers.new", 0), new, &label, false, "") {
            self.replace_builder(world, Replace::New);
        }

        let strings = &self.strings;
        let cards: Vec<finder::Card> = entries
            .iter()
            .map(|(entry, name, design)| {
                let (place, from) = match entry {
                    Entry::Saved(_) => (0, "ui.servers.own"),
                    Entry::Preset(_) => (1, "ui.servers.ready_made"),
                };
                let case = registry.chassis.get(&design.chassis);
                let height = case.map_or_else(Vec::new, |c| {
                    let units = c.spec.item.rack_units;
                    vec![(units.into(), format!("{units}U"))]
                });
                let listed = parts_list(registry, design);
                let parts: Vec<&str> = listed.iter().map(|(id, _)| name_of(registry, id)).collect();
                finder::Card {
                    name: name.clone(),
                    words: format!("{} {}", name_of(registry, &design.chassis), parts.join(" ")),
                    tags: vec![vec![(place, strings.get(from))], height],
                    keys: vec![shop.price(registry, design).map_or(0, Money::cents)],
                }
            })
            .collect();
        let bar = finder::Bar {
            filters: &finder::names(strings, &["source", "height"]),
            sorts: &[
                finder::sort(strings, "listed", finder::By::Given),
                finder::sort(strings, "cheapest", finder::By::Low(0)),
                finder::sort(strings, "dearest", finder::By::High(0)),
                finder::sort(strings, "name", finder::By::Name),
            ],
        };
        let found = finder::find(
            pass,
            strings,
            &mut self.finds,
            "designs",
            "servers.designs.find",
            list,
            &bar,
            &cards,
        );
        let (shown, column) = (found.shown, list);
        let list = found.rest;
        let mut chosen = self
            .servers
            .chosen
            .as_ref()
            .and_then(|c| entries.iter().position(|e| e.0 == *c))
            .unwrap_or(0);
        if found.changed {
            pass.scroll_to_top(DESIGNS);
            let kept = finder::keep(chosen, shown.iter().copied());
            if kept != chosen {
                chosen = kept;
                self.servers.chosen = Some(entries[kept].0.clone());
                self.servers.extra = 0;
                self.servers.armed = None;
                pass.scroll_to_top(DETAILS);
            }
        }
        let at = shown.iter().position(|&i| i == chosen);
        let ready_made = strings.get("ui.servers.ready_made");
        let own = strings.get("ui.servers.own");
        let clicked = pass.list(
            DESIGNS,
            list,
            TALL_ROW,
            shown.len(),
            Some(at.unwrap_or(usize::MAX)),
            |pass, i, row, _| {
                let i = shown[i];
                let (entry, name, design) = &entries[i];
                let kind = match entry {
                    Entry::Saved(_) => &own,
                    Entry::Preset(_) => &ready_made,
                };
                let under = format!("{kind}, {}", name_of(registry, &design.chassis));
                let cost = price_of(world, design);
                // A design is locked if any part in it is.
                let reputation = world.game.business().unlock_reputation();
                let locked = parts_list(registry, design)
                    .iter()
                    .any(|(id, _)| !trusted_with(registry, id, reputation));
                let colors = row_colors(i == chosen);
                locked_row(pass, row, colors, [name, &cost], &under, locked);
            },
        );
        if shown.is_empty() {
            finder::nothing(pass, strings, list);
        }
        let clicked = clicked.map(|i| shown[i]);
        if let Some(index) = clicked {
            self.servers.chosen = Some(entries[index].0.clone());
            self.servers.extra = 0;
            self.servers.armed = None;
            pass.scroll_to_top(DETAILS);
        }
        let Some((entry, name, design)) = entries.get(clicked.unwrap_or(chosen)) else {
            return;
        };

        let x = column.right() + 4;
        let details = Rect::new(x, area.y, area.right() - x, area.h - 2 * (BUTTON + 3));
        let found = report(registry, design);
        let strings = &self.strings;
        let mut rows = Vec::new();
        wrapped(pass, details, name, theme::HEADING, &mut rows);
        if let Entry::Preset(id) = entry {
            let about = registry.server_design.get(id).map(|e| &e.description);
            if let Some(about) = about.filter(|d| !d.is_empty()) {
                wrapped(pass, details, about, theme::TEXT_SOFT, &mut rows);
            }
        }
        let cost = strings
            .get("ui.servers.each")
            .replacen("{}", &price_of(world, design), 1)
            .replacen(
                "{}",
                &duration(
                    strings,
                    world
                        .game
                        .shop()
                        .hurried(delivery_minutes(registry, design)),
                ),
                1,
            );
        wrapped(pass, details, &cost, theme::MONEY, &mut rows);
        for fault in &found.faults {
            let place = words::slot_name(strings, registry, design, fault.slot);
            let line = format!("{place}: {}", say(strings, &fault.reason));
            wrapped(pass, details, &line, theme::WARNING, &mut rows);
        }
        for reason in &found.missing {
            wrapped(
                pass,
                details,
                &say(strings, reason),
                theme::WARNING,
                &mut rows,
            );
        }
        for reason in &found.warnings {
            wrapped(
                pass,
                details,
                &say(strings, reason),
                theme::HEADING,
                &mut rows,
            );
        }
        rows.push((String::new(), theme::TEXT));
        for (id, count) in parts_list(registry, design) {
            let line = format!("{count} \u{d7} {}", name_of(registry, &id));
            wrapped(pass, details, &line, theme::TEXT, &mut rows);
        }
        rows.push((String::new(), theme::TEXT));
        for line in words::figures(strings, &found.figures) {
            wrapped(pass, details, &line, theme::TEXT, &mut rows);
        }
        text_area(pass, DETAILS, details, &rows);

        // Ordering, on a line of its own.
        let y = details.bottom() + 3;
        let count = self.servers.extra + 1;
        let less = Rect::new(x, y, 16, BUTTON);
        let more = Rect::new(x + 40, y, 16, BUTTON);
        if action_button(pass, WidgetId("servers.less", 0), less, "-", count > 1, "") {
            self.servers.extra -= 1;
        }
        let shown = count.to_string();
        let middle = x + 28 - pass.font().width(&shown) / 2;
        pass.text(middle, y + 4, &shown, theme::TEXT);
        let room = count < MAX_ORDER_COUNT;
        if action_button(pass, WidgetId("servers.more", 0), more, "+", room, "") {
            self.servers.extra += 1;
        }
        let strings = &self.strings;
        let stop = blocked(world, strings, name, design, count);
        let order = Rect::new(x + 60, y, 160, BUTTON);
        let total = world
            .game
            .shop()
            .price(registry, design)
            .map_or(Money::ZERO, |p| {
                Money::from_cents(p.cents().saturating_mul(i64::from(count)))
            });
        let label = strings.with("ui.servers.order", &money(total));
        let tip = stop.clone().unwrap_or_default();
        let id = WidgetId("servers.order", 0);
        if action_button(pass, id, order, &label, stop.is_none(), &tip) {
            actions.push(Action::Issue(Command::OrderServers {
                name: name.clone(),
                design: design.clone(),
                count,
            }));
            self.servers.extra = 0;
            self.servers.tab = Tab::Orders;
        }
        if let Some(stop) = stop {
            let room = area.right() - order.right() - 6;
            let stop = pass.font().fit(&stop, room);
            pass.text(order.right() + 4, y + 4, &stop, theme::WARNING);
        }

        // What else can be done with the design.
        let y = y + BUTTON + 3;
        let arming = self.servers.armed == Some(Replace::Open(entry.clone()));
        let edit = if arming {
            "ui.servers.discard"
        } else {
            "ui.servers.edit"
        };
        let width = (area.right() - x) / 3;
        let place = |i: i32| Rect::new(x + i * width, y, width - 2, BUTTON);
        let edit = self.strings.get(edit);
        if pass.button(WidgetId("servers.edit", 0), place(0), &edit, false, "") {
            self.replace_builder(world, Replace::Open(entry.clone()));
        }
        let copy = self.strings.get("ui.servers.copy");
        if pass.button(WidgetId("servers.copy", 0), place(1), &copy, false, "") {
            let wanted = self.strings.with("ui.servers.copy_name", name);
            actions.push(Action::Issue(Command::SaveDesign {
                number: None,
                name: unused_name(world, &wanted),
                design: design.clone(),
            }));
        }
        if let Entry::Saved(number) = entry {
            let delete = self.strings.get("ui.servers.delete");
            if pass.button(WidgetId("servers.delete", 0), place(2), &delete, false, "") {
                actions.push(Action::Issue(Command::DeleteDesign { number: *number }));
            }
        }
    }

    fn orders_tab(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let orders = world.game.shop().orders();
        let half = area.w / 2 - 2;
        pass.text(
            area.x + 3,
            area.y + 2,
            &strings.get("ui.servers.on_the_way"),
            theme::HEADING,
        );
        let list = Rect::new(area.x, area.y + 12, half, area.h - 12 - BUTTON - 3);
        let chosen = self
            .servers
            .order
            .and_then(|n| orders.iter().position(|o| o.number == n))
            .unwrap_or(0);
        let clicked = pass.list(
            ORDERS,
            list,
            TALL_ROW,
            orders.len(),
            Some(chosen),
            |pass, i, row, _| {
                let order = &orders[i];
                let name = inventory::order_name(strings, world.registry, order);
                let under = inventory::arrival(strings, world, order);
                let paid = money(order.paid());
                tall_row(pass, row, row_colors(i == chosen), [&name, &paid], &under);
            },
        );
        if let Some(index) = clicked {
            self.servers.order = Some(orders[index].number);
            pass.scroll_to_top(DETAILS);
        }
        let picked = orders.get(clicked.unwrap_or(chosen));
        let bottom = Rect::new(list.x, list.bottom() + 3, half, BUTTON);
        match picked {
            // Parts that a job sent for come whatever happens.
            Some(order) if order.supplies => {
                let note = strings.get("ui.servers.supplies_stay");
                let note = pass.font().fit(&note, half - 6);
                pass.text(bottom.x + 3, bottom.y + 4, &note, theme::TEXT_SOFT);
            }
            Some(order) => {
                let label = strings.with("ui.servers.cancel", &money(order.paid()));
                if pass.button(WidgetId("servers.cancel", 0), bottom, &label, false, "") {
                    actions.push(Action::Issue(Command::CancelOrder {
                        number: order.number,
                    }));
                }
            }
            None => {
                let none = strings.get("ui.servers.no_orders");
                pass.text(bottom.x + 3, bottom.y + 4, &none, theme::TEXT_SOFT);
            }
        }

        // What is in the order that is picked, and the way to the store.
        let x = area.right() - half;
        let details = Rect::new(x, list.y, half, list.h);
        let mut rows = Vec::new();
        if let Some(order) = picked {
            for line in inventory::order_lines(world.registry, order) {
                wrapped(pass, details, &line, theme::TEXT, &mut rows);
            }
        }
        text_area(pass, DETAILS, details, &rows);
        let open = Rect::new(x, bottom.y, half, BUTTON);
        let label = strings.get("ui.servers.open_inventory");
        if pass.button(WidgetId("servers.inventory", 0), open, &label, false, "") {
            actions.push(Action::Open(Screen::Inventory));
        }
    }
}
