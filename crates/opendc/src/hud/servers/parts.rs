//! Ordering racks, power gear, switches, cables and modules.

use opendc_data::{Id, Registry};
use opendc_sim::server::{Goods, MAX_PART_COUNT, goods_minutes, trusted_with};
use opendc_sim::{Command, GameState, Money};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::words::{duration, name_of};
use super::{Tab, action_button, not_sold, row_colors};
use crate::catalog::money;
use crate::hud::{Action, Hud, World, finder, shelf, text_area, wrapped};

/// The kinds that can be ordered here, in the order a rack gets filled.
pub const KINDS: [&str; 13] = [
    "rack",
    "rack_shelf",
    "switch",
    "net_module",
    "pdu",
    "panel",
    "power_unit",
    "breaker",
    "cable",
    "transceiver",
    "cooling_unit",
    // Spares, for when one dies, new or used.
    "drive",
    "psu",
];
const BUTTON: i32 = 16;
const KIND_WIDTH: i32 = 86;
const LIST_WIDTH: i32 = 252;
const LIST: WidgetId = WidgetId("servers.parts", 0);
const ABOUT: WidgetId = WidgetId("servers.part_about", 0);

#[derive(Default)]
pub struct PartsState {
    kind: usize,
    chosen: Option<Id>,
    /// How many to order, less one.
    extra: u16,
    /// Which of a cable's lengths, from the shortest.
    length: usize,
}

impl PartsState {
    pub fn show(&mut self, kind: &str) {
        if let Some(at) = KINDS.iter().position(|&k| k == kind) {
            *self = Self {
                kind: at,
                ..Self::default()
            };
        }
    }
}

/// The parts of a kind that can be used on the game's mains, cheapest first.
fn offered(registry: &Registry, game: &GameState, kind: &str) -> Vec<Id> {
    let region = game.plant().region();
    let suits = |id: &Id| {
        let regions = match kind {
            "pdu" => registry.pdu.get(id).map(|e| &e.spec.item.regions),
            "panel" => registry.panel.get(id).map(|e| &e.spec.item.regions),
            "power_unit" => registry.power_unit.get(id).map(|e| &e.spec.item.regions),
            "breaker" => registry.breaker.get(id).map(|e| &e.spec.item.regions),
            "cooling_unit" => registry.cooling_unit.get(id).map(|e| &e.spec.item.regions),
            _ => None,
        };
        regions.is_none_or(|r| r.contains(region))
    };
    // What is fitted to a rack is bought as it is fitted, in the cooling
    // window.
    let fitted = |id: &Id| {
        kind == "cooling_unit"
            && registry
                .cooling_unit
                .get(id)
                .is_some_and(|u| u.spec.item.role.fits_a_rack())
    };
    let mut found: Vec<(i64, Id)> = registry
        .parts(kind)
        .into_iter()
        .filter(|p| suits(p.id) && !fitted(p.id))
        .map(|p| (p.listing.price, p.id.clone()))
        .collect();
    found.sort();
    found.into_iter().map(|(_, id)| id).collect()
}

impl Hud {
    pub(super) fn parts_tab(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        actions: &mut Vec<Action>,
    ) {
        let registry = world.registry;
        let mut switched = false;
        for (i, kind) in KINDS.iter().enumerate() {
            let rect = Rect::new(area.x, area.y + 18 * i as i32, KIND_WIDTH, BUTTON);
            let on = self.servers.parts.kind == i;
            let label = self.strings.get(&format!("ui.kind.{kind}"));
            if pass.button(WidgetId("servers.kind", i as u32), rect, &label, on, "") && !on {
                self.servers.parts = PartsState {
                    kind: i,
                    ..PartsState::default()
                };
                switched = true;
            }
        }
        if switched {
            pass.scroll_to_top(LIST);
            pass.scroll_to_top(ABOUT);
        }

        let parts = offered(registry, world.game, KINDS[self.servers.parts.kind]);
        let column = Rect::new(area.x + KIND_WIDTH + 4, area.y, LIST_WIDTH, area.h);
        let kind = KINDS[self.servers.parts.kind];
        let cards = shelf::cards(registry, &self.strings, kind, &parts);
        let bar = finder::Bar {
            filters: &shelf::filters(&self.strings, kind),
            sorts: &shelf::sorts(&self.strings, kind),
        };
        let found = finder::find(
            pass,
            &self.strings,
            &mut self.finds,
            &format!("order.{kind}"),
            "servers.parts.find",
            column,
            &bar,
            &cards,
        );
        let (shown, list) = (found.shown, found.rest);
        if found.changed {
            pass.scroll_to_top(LIST);
        }
        let mut chosen = self
            .servers
            .parts
            .chosen
            .as_ref()
            .and_then(|c| parts.iter().position(|p| p == c))
            .unwrap_or(0);
        if found.changed
            && !shown.contains(&chosen)
            && let Some(&first) = shown.first()
        {
            chosen = first;
            self.servers.parts.extra = 0;
            self.servers.parts.length = 0;
        }
        let at = shown.iter().position(|&i| i == chosen);
        let reputation = world.game.business().trust(registry);
        let clicked = pass.list(
            LIST,
            list,
            12,
            shown.len(),
            Some(at.unwrap_or(usize::MAX)),
            |pass, i, row, hovered| {
                let i = shown[i];
                let id = &parts[i];
                if hovered && let Some(part) = self.parts.get(id) {
                    pass.hint(&part.from);
                }
                let mut color = row_colors(i == chosen)[0];
                // What suppliers will not sell yet stands out.
                if i != chosen && !trusted_with(registry, id, reputation) {
                    color = theme::WARNING;
                }
                let price = registry.listing(id).map_or_else(String::new, |l| {
                    money(world.game.shop().charged(Money::from_units(l.price)))
                });
                let w = pass.font().width(&price);
                let mut room = row.w - w - 12;
                if !trusted_with(registry, id, reputation) {
                    room -= shelf::LOCK_ROOM;
                    let x = row.right() - w - 3 - shelf::LOCK_ROOM;
                    shelf::padlock(pass, x, row.y + 2, color);
                }
                let name = pass.font().fit(name_of(registry, id), room);
                pass.text(row.x + 3, row.y + 3, &name, color);
                pass.text(row.right() - w - 3, row.y + 3, &price, color);
            },
        );
        if shown.is_empty() {
            finder::nothing(pass, &self.strings, list);
        }
        let clicked = clicked.map(|i| shown[i]);
        if let Some(index) = clicked
            && index != chosen
        {
            self.servers.parts.extra = 0;
            self.servers.parts.length = 0;
            pass.scroll_to_top(ABOUT);
        }
        let Some(id) = parts.get(clicked.unwrap_or(chosen)).cloned() else {
            return;
        };
        self.servers.parts.chosen = Some(id.clone());

        let x = column.right() + 4;
        let width = area.right() - x;
        let lengths = registry.cable.get(&id).map(|c| &c.spec.item.lengths_m);
        let controls = if lengths.is_some() { 4 } else { 3 };
        let about = Rect::new(x, area.y, width, area.h - controls * (BUTTON + 3));
        let strings = &self.strings;
        let mut rows = Vec::new();
        if let Some(part) = self.parts.get(&id) {
            wrapped(pass, about, &part.name, theme::HEADING, &mut rows);
            if !part.description.is_empty() {
                wrapped(pass, about, &part.description, theme::TEXT_SOFT, &mut rows);
            }
            rows.push((String::new(), theme::TEXT));
            for (label, value) in &part.details {
                let line = format!("{label}: {value}");
                wrapped(pass, about, &line, theme::TEXT, &mut rows);
            }
        }
        text_area(pass, ABOUT, about, &rows);

        // A minus, a figure and a plus. Returns the step taken.
        let stepper = |pass: &mut Pass<'_>,
                       name: &'static str,
                       y: i32,
                       label: &str,
                       shown: &str,
                       down: bool,
                       up: bool| {
            pass.text(x + 2, y + 4, label, theme::TEXT);
            let less = Rect::new(x + 70, y, 16, BUTTON);
            let more = Rect::new(x + 130, y, 16, BUTTON);
            let mut step = 0_isize;
            if action_button(pass, WidgetId(name, 0), less, "-", down, "") {
                step -= 1;
            }
            let middle = x + 108 - pass.font().width(shown) / 2;
            pass.text(middle, y + 4, shown, theme::TEXT);
            if action_button(pass, WidgetId(name, 1), more, "+", up, "") {
                step += 1;
            }
            step
        };
        let mut y = about.bottom() + 3;
        let mut length_m = 0;
        if let Some(lengths) = lengths {
            let at = self.servers.parts.length.min(lengths.len() - 1);
            length_m = lengths[at];
            let step = stepper(
                pass,
                "servers.length",
                y,
                &strings.get("ui.servers.length"),
                &crate::locale::metres(length_m.into()),
                at > 0,
                at + 1 < lengths.len(),
            );
            self.servers.parts.length = at.saturating_add_signed(step);
            y += BUTTON + 3;
        }
        let count = self.servers.parts.extra + 1;
        let step = stepper(
            pass,
            "servers.count",
            y,
            &strings.get("ui.servers.count"),
            &count.to_string(),
            count > 1,
            count < MAX_PART_COUNT,
        );
        // Cables and modules are bought by the handful.
        let jump = if count >= 10 { 5 } else { 1 };
        self.servers.parts.extra = self
            .servers
            .parts
            .extra
            .saturating_add_signed(step as i16 * jump)
            .min(MAX_PART_COUNT - 1);
        y += BUTTON + 3;

        let command = Command::OrderParts {
            part: id.clone(),
            length_m,
            count,
        };
        let goods = Goods::Part {
            part: id.clone(),
            length_m,
        };
        let unsold = not_sold(strings, world, &id);
        let stop = unsold.or_else(|| {
            let error = world.game.quote(registry, &command).error?;
            Some(strings.get(error.key()))
        });
        let shop = world.game.shop();
        let each = shop.goods_price(registry, &goods).unwrap_or(Money::ZERO);
        let total = Money::from_cents(each.cents().saturating_mul(i64::from(count)));
        let label = strings.with("ui.servers.order", &money(total));
        let rect = Rect::new(x, y, width, BUTTON);
        let tip = stop.clone().unwrap_or_default();
        if action_button(
            pass,
            WidgetId("servers.buy", 0),
            rect,
            &label,
            stop.is_none(),
            &tip,
        ) {
            actions.push(Action::Issue(command));
            self.servers.parts.extra = 0;
            self.servers.tab = Tab::Orders;
        }
        y += BUTTON + 3;
        let (note, color) = match stop {
            Some(stop) => (stop, theme::WARNING),
            None => {
                let wait = duration(strings, goods_minutes(registry, &goods));
                (strings.with("ui.servers.arrives", &wait), theme::TEXT_SOFT)
            }
        };
        let note = pass.font().fit(&note, width - 4);
        pass.text(x + 2, y + 4, &note, color);
    }
}
