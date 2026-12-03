//! The rivals: who competes, what they are doing, and the clients who left
//! and may be won back.

use opendc_sim::Command;
use opendc_sim::business::{Departed, Leaving, RivalNow};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::{BUTTON, command_button};
use crate::hud::column::Column;
use crate::hud::words::fill;
use crate::hud::{Action, Hud, World};

/// The offers that can be made: percent off.
const OFFERS: [u8; 3] = [0, 10, 20];
const OFFER_WIDTH: i32 = 96;
const ROW: i32 = BUTTON + 6;

fn status_words(strings: &crate::strings::Strings, now: RivalNow) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    for (days, key) in [
        (now.cut_days, "ui.business.rivals.cut"),
        (now.down_days, "ui.business.rivals.down"),
        (now.launch_days, "ui.business.rivals.launch"),
    ] {
        if days > 0 {
            parts.push(strings.with(key, &days.to_string()));
        }
    }
    (!parts.is_empty()).then(|| parts.join(" "))
}

fn why_key(why: Leaving) -> &'static str {
    match why {
        Leaving::Cancelled => "cancelled",
        Leaving::Unhappy => "unhappy",
        Leaving::GaveUp => "gave_up",
        Leaving::Declined => "declined",
        Leaving::Dropped => "dropped",
        Leaving::Unpaid => "unpaid",
        Leaving::Rival => "rival",
    }
}

impl Hud {
    pub(super) fn rivals_tab(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let (registry, business) = (world.registry, world.game.business());
        let mut column = Column::new(area);

        column.text(
            pass,
            &strings.get("ui.business.rivals.heading"),
            theme::HEADING,
        );
        let rivals: Vec<_> = business.rivals(registry).collect();
        if rivals.is_empty() {
            column.text(
                pass,
                &strings.get("ui.business.rivals.none"),
                theme::TEXT_SOFT,
            );
        }
        for (id, now) in rivals {
            let Some(entry) = registry.rival.get(id) else {
                continue;
            };
            let price = opendc_sim::business::Business::rival_price(registry, id, now);
            let line = fill(
                strings,
                "ui.business.rivals.price",
                &[&entry.name, &price.to_string()],
            );
            column.text(pass, &line, theme::TEXT);
            column.text(pass, &entry.spec.about, theme::TEXT_SOFT);
            if let Some(status) = status_words(strings, now) {
                column.text(pass, &status, theme::WARNING);
            }
            column.gap();
        }

        column.gap();
        column.text(
            pass,
            &strings.get("ui.business.rivals.lost_heading"),
            theme::HEADING,
        );
        let lost = business.departed();
        if lost.is_empty() {
            column.text(
                pass,
                &strings.get("ui.business.rivals.nobody"),
                theme::TEXT_SOFT,
            );
            return;
        }
        column.text(
            pass,
            &strings.get("ui.business.rivals.lost_hint"),
            theme::TEXT_SOFT,
        );
        column.gap();
        for one in lost {
            if column.room() < ROW {
                break;
            }
            let y = column.y;
            column.y += ROW;
            self.lost_row(pass, world, area, y, one, actions);
        }
    }

    fn lost_row(
        &self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        y: i32,
        one: &Departed,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let (registry, business) = (world.registry, world.game.business());
        let mut why = strings.get(&format!("ui.business.rivals.why.{}", why_key(one.why)));
        if let Some(rival) = one.rival.as_ref().and_then(|r| registry.rival.get(r)) {
            why = format!("{why} ({})", rival.name);
        }
        let text = fill(
            strings,
            "ui.business.rivals.lost_row",
            &[&one.name, &why, &one.days_left.to_string()],
        );
        pass.text(area.x + 2, y + 4, &text, theme::TEXT);
        let mut x =
            area.right() - OFFER_WIDTH * OFFERS.len() as i32 - 2 * (OFFERS.len() as i32 - 1);
        for discount in OFFERS {
            let chance = business.win_back_chance(registry, one, discount);
            let label = if discount == 0 {
                strings.with("ui.business.rivals.offer_plain", &chance.to_string())
            } else {
                fill(
                    strings,
                    "ui.business.rivals.offer",
                    &[&discount.to_string(), &chance.to_string()],
                )
            };
            let rect = Rect::new(x, y, OFFER_WIDTH, BUTTON);
            command_button(
                pass,
                strings,
                world,
                (
                    WidgetId("business.win_back", one.number * 100 + u32::from(discount)),
                    rect,
                ),
                &label,
                Command::WinBack {
                    number: one.number,
                    discount,
                },
                actions,
            );
            x += OFFER_WIDTH + 2;
        }
    }
}
