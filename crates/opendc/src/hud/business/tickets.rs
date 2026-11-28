//! The support queue, and how each kind of ticket is handled.

use opendc_data::Id;
use opendc_sim::Command;
use opendc_sim::business::{Priority, SUPPORT_HOURS, Ticket};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::{BUTTON, TALL_ROW};
use crate::catalog::money;
use crate::hud::column::Column;
use crate::hud::servers::{row_colors, tall_row};
use crate::hud::words::{duration, fill, name_of};
use crate::hud::{Action, Hud, World};

const QUEUE: i32 = 270;
const TICKETS: WidgetId = WidgetId("business.tickets", 0);
const KINDS: WidgetId = WidgetId("business.kinds", 0);

fn priority_key(priority: Priority) -> &'static str {
    match priority {
        Priority::High => "ui.business.priority.high",
        Priority::Normal => "ui.business.priority.normal",
        Priority::Low => "ui.business.priority.low",
    }
}

impl Hud {
    pub(super) fn tickets_tab(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let (registry, business) = (world.registry, world.game.business());
        let now = world.game.tick();

        // The queue, in the order the work is taken up.
        let mut queue: Vec<&Ticket> = business.tickets().iter().collect();
        queue.sort_by_key(|t| (business.priority(&t.kind), t.due, t.number));
        let mut column = Column::new(Rect::new(area.x, area.y, QUEUE, area.h));
        let hours = fill(
            strings,
            "ui.business.desk_hours",
            &[
                &format!("{:02}:00", SUPPORT_HOURS.0),
                &format!("{:02}:00", SUPPORT_HOURS.1),
            ],
        );
        column.text(pass, &hours, theme::TEXT_SOFT);
        column.gap();
        let list = column.rest(0);
        if queue.is_empty() {
            column.text(pass, &strings.get("ui.business.no_tickets"), theme::TEXT);
        } else {
            pass.list(
                TICKETS,
                list,
                TALL_ROW,
                queue.len(),
                None,
                |pass, i, row, _| {
                    let ticket = queue[i];
                    let who = business
                        .client(ticket.client)
                        .map_or("?", |c| c.name.as_str());
                    let by = strings.get(if business.is_automated(&ticket.kind) {
                        "ui.business.by.tools"
                    } else if ticket.hands_on {
                        "ui.business.by.technician"
                    } else {
                        "ui.business.by.desk"
                    });
                    let due = if ticket.late || ticket.due <= now {
                        strings.get("ui.business.late")
                    } else {
                        let left = duration(strings, ticket.due - now);
                        strings.with("ui.business.due_in", &left)
                    };
                    let mut colors = row_colors(false);
                    if ticket.late {
                        colors[1] = theme::WARNING;
                    }
                    let name = name_of(registry, &ticket.kind);
                    let under = format!("{who}, {by}, {due}");
                    tall_row(pass, row, colors, [name, ""], &under);
                },
            );
        }

        // How each kind is handled.
        let x = area.x + QUEUE + 4;
        let side = Rect::new(x, area.y, area.right() - x, area.h);
        let mut column = Column::new(side);
        column.text(
            pass,
            &strings.get("ui.business.kinds_help"),
            theme::TEXT_SOFT,
        );
        column.gap();
        let kinds: Vec<&Id> = registry.ticket.keys().collect();
        let mut pressed = Vec::new();
        pass.list(
            KINDS,
            column.rest(0),
            BUTTON + 2,
            kinds.len(),
            None,
            |pass, i, row, _| {
                let id = kinds[i];
                let Some(entry) = registry.ticket.get(id) else {
                    return;
                };
                let auto_x = row.right() - 80;
                let priority_x = auto_x - 56;
                let name = pass.font().fit(&entry.name, priority_x - row.x - 6);
                pass.text(row.x + 3, row.y + 5, &name, theme::TEXT);

                let priority = business.priority(id);
                let next = match priority {
                    Priority::High => Priority::Normal,
                    Priority::Normal => Priority::Low,
                    Priority::Low => Priority::High,
                };
                let rect = Rect::new(priority_x, row.y + 1, 54, BUTTON);
                let tip = strings.get("ui.business.priority_help");
                let label = strings.get(priority_key(priority));
                let button = WidgetId("business.priority", i as u32);
                if pass.button(button, rect, &label, false, &tip) {
                    pressed.push(Command::SetTicketPriority {
                        kind: id.clone(),
                        priority: next,
                    });
                }
                let Some(fee) = entry.spec.automate_fee else {
                    return;
                };
                let on = business.is_automated(id);
                let rect = Rect::new(auto_x, row.y + 1, 78, BUTTON);
                let fee = money(opendc_sim::Money::from_units(fee));
                let monthly = money(opendc_sim::Money::from_units(entry.spec.automate_monthly));
                let (label, tip) = if on {
                    (
                        strings.get("ui.business.automated"),
                        strings.with("ui.business.automate_off", &monthly),
                    )
                } else {
                    (
                        strings.with("ui.business.automate", &fee),
                        fill(strings, "ui.business.automate_help", &[&fee, &monthly]),
                    )
                };
                let button = WidgetId("business.automate", i as u32);
                if pass.button(button, rect, &label, on, &tip) {
                    pressed.push(Command::SetAutomation {
                        kind: id.clone(),
                        on: !on,
                    });
                }
            },
        );
        actions.extend(pressed.into_iter().map(Action::Issue));
    }
}
