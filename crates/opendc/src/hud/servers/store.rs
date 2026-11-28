//! What the store holds.

use opendc_data::Registry;
use opendc_sim::plant::{Kind, Stock};
use opendc_sim::server::{Goods, Order};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::words::{fill, name_of};
use super::{TALL_ROW, action_button, row_colors, tall_row};
use crate::gear::{label, model};
use crate::hud::{Action, Hud, Screen, World};
use crate::strings::Strings;
use crate::tools::Tool;

const BUTTON: i32 = 16;
const STORE: WidgetId = WidgetId("servers.store", 0);

/// What an order is called in the list.
pub fn order_name(strings: &Strings, registry: &Registry, order: &Order) -> String {
    let count = order.count().to_string();
    if !order.name.is_empty() {
        return format!("{count} \u{d7} {}", order.name);
    }
    match order.lines.as_slice() {
        [line] => match &line.goods {
            Goods::Part { part, .. } => format!("{count} \u{d7} {}", name_of(registry, part)),
            Goods::Server(_) | Goods::Client(_) => count,
        },
        _ => strings.with("ui.servers.supplies", &count),
    }
}

enum Entry {
    Gear(u32),
    Spare(Stock, u32),
}

impl Hud {
    pub(super) fn store_side(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let (registry, game) = (world.registry, world.game);
        let plant = game.plant();
        let used = plant.store_used(registry, game.shop());
        let capacity = plant.store_capacity(registry, game.campus());
        let heading = fill(
            strings,
            "ui.servers.store",
            &[&used.to_string(), &capacity.to_string()],
        );
        pass.text(area.x + 3, area.y + 2, &heading, theme::HEADING);

        // The newest arrivals first, then the spare cables and modules.
        let mut gear: Vec<u32> = plant.stored().map(|(id, _)| id).collect();
        gear.reverse();
        let entries: Vec<Entry> = gear
            .into_iter()
            .map(Entry::Gear)
            .chain(
                plant
                    .spares()
                    .map(|(stock, count)| Entry::Spare(stock.clone(), count)),
            )
            .collect();
        let rect = Rect::new(area.x, area.y + 12, area.w, area.h - 12 - BUTTON - 3);
        let chosen = self.servers.stored.and_then(|id| {
            entries
                .iter()
                .position(|e| matches!(e, Entry::Gear(g) if *g == id))
        });
        let clicked = pass.list(
            STORE,
            rect,
            TALL_ROW,
            entries.len(),
            Some(chosen.unwrap_or(usize::MAX)),
            |pass, i, row, _| {
                let colors = row_colors(chosen == Some(i));
                match &entries[i] {
                    Entry::Gear(id) => {
                        let Some(item) = plant.item(*id) else {
                            return;
                        };
                        let name = label(strings, item);
                        tall_row(pass, row, colors, [&name, ""], model(registry, item));
                    }
                    Entry::Spare(stock, count) => {
                        let mut name = format!("{count} \u{d7} {}", name_of(registry, &stock.part));
                        if stock.length_m > 0 {
                            name = format!("{name}, {} m", stock.length_m);
                        }
                        let under = strings.get("ui.servers.spare");
                        tall_row(pass, row, colors, [&name, ""], &under);
                    }
                }
            },
        );
        if let Some(index) = clicked {
            self.servers.stored = match entries[index] {
                Entry::Gear(id) => Some(id),
                Entry::Spare(..) => None,
            };
        }

        let y = rect.bottom() + 3;
        let picked = self.servers.stored.and_then(|id| {
            let item = plant.item(id)?;
            entries
                .iter()
                .any(|e| matches!(e, Entry::Gear(g) if *g == id))
                .then_some((id, item))
        });
        let wall = match picked.map(|(_, item)| &item.kind) {
            Some(Kind::Rack(_)) => Some(false),
            Some(Kind::Panel(_)) => Some(true),
            _ => None,
        };
        match (picked, wall) {
            (Some((id, item)), Some(wall)) => {
                let text = strings.with("ui.servers.place", &label(strings, item));
                let button = Rect::new(area.x, y, area.w, BUTTON);
                let widget = WidgetId("servers.place", 0);
                if action_button(pass, widget, button, &text, true, "") {
                    actions.push(Action::PickTool(Some(Tool::Place { gear: id, wall })));
                    actions.push(Action::Close(Screen::Servers));
                }
            }
            _ => {
                let key = if entries.is_empty() {
                    "ui.servers.store_empty"
                } else if picked.is_some() {
                    "ui.servers.mount_hint"
                } else {
                    "ui.servers.place_hint"
                };
                let note = pass.font().fit(&strings.get(key), area.w - 6);
                pass.text(area.x + 3, y + 4, &note, theme::TEXT_SOFT);
            }
        }
    }
}
