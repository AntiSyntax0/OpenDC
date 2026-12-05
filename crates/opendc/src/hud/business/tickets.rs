//! The support queue, and how each kind of ticket is handled.

use opendc_data::Id;
use opendc_data::defs::StaffJob;
use opendc_sim::Command;
use opendc_sim::Complexity;
use opendc_sim::business::{Assignee, PIN_WAIT_MINUTES, Priority, SUPPORT_HOURS, Ticket};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::{BUTTON, TALL_ROW};
use crate::catalog::money;
use crate::hud::column::Column;
use crate::hud::finder;
use crate::hud::maintenance::{assignee_words, next_assignee};
use crate::hud::servers::{row_colors, tall_row};
use crate::hud::words::{duration, fill, name_of};
use crate::hud::{Action, Hud, World};
use crate::strings::Strings;

const QUEUE: i32 = 270;
/// The width of the button that says who a kind of ticket is pinned to.
const PIN_W: i32 = 84;
const TICKETS: WidgetId = WidgetId("business.tickets", 0);
const KINDS: WidgetId = WidgetId("business.kinds", 0);

fn priority_key(priority: Priority) -> &'static str {
    match priority {
        Priority::High => "ui.business.priority.high",
        Priority::Normal => "ui.business.priority.normal",
        Priority::Low => "ui.business.priority.low",
    }
}

/// One ticket, and the ways to answer it. Returns whether to go back.
fn answer_panel(
    pass: &mut Pass<'_>,
    strings: &Strings,
    world: &World<'_>,
    ticket: &Ticket,
    side: Rect,
    actions: &mut Vec<Action>,
) -> bool {
    let (registry, business) = (world.registry, world.game.business());
    let mut column = Column::new(Rect::new(side.x, side.y, side.w, side.h - BUTTON - 2));
    column.text(pass, name_of(registry, &ticket.kind), theme::HEADING);
    let who = business
        .client(ticket.client)
        .map_or("?", |c| c.name.as_str());
    column.text(pass, who, theme::TEXT_SOFT);
    column.gap();
    let case = ticket.case(registry);
    if business.is_automated(registry, &ticket.kind) {
        let text = strings.get("ui.business.ticket.by_tools");
        column.text(pass, &text, theme::TEXT);
    } else if ticket.hands_on {
        let console = registry
            .ticket
            .get(&ticket.kind)
            .is_some_and(|k| k.spec.console);
        let text = strings.get(if console {
            "ui.business.ticket.no_console"
        } else {
            "ui.business.ticket.hands_on"
        });
        column.text(pass, &text, theme::TEXT);
    } else if let Some(case) = case {
        column.text(pass, &format!("\"{}\"", case.says), theme::TEXT);
        column.gap();
        let text = strings.get("ui.business.ticket.what");
        column.text(pass, &text, theme::HEADING);
        column.gap();
        for (i, answer) in case.answers.into_iter().enumerate() {
            let wrong = ticket.tried & (1 << i) != 0;
            // An answer may take two lines, so each is text with a button.
            column.text(
                pass,
                &format!("{}. {answer}", i + 1),
                if wrong { theme::TEXT_SOFT } else { theme::TEXT },
            );
            let rect = Rect::new(side.x + 12, column.y + 1, 150, BUTTON);
            column.y += BUTTON + 6;
            let label = if wrong {
                strings.get("ui.business.ticket.not_that")
            } else {
                strings.with("ui.business.ticket.reply", &(i + 1).to_string())
            };
            let command = Command::AnswerTicket {
                ticket: ticket.number,
                choice: i as u8,
            };
            let id = WidgetId("business.answer", i as u32);
            if crate::hud::servers::action_button(pass, id, rect, &label, !wrong, "") {
                actions.push(Action::Issue(command));
            }
        }
        let text = strings.get("ui.business.ticket.help");
        column.text(pass, &text, theme::TEXT_SOFT);
    } else {
        let text = strings.get("ui.business.ticket.no_case");
        column.text(pass, &text, theme::TEXT);
    }
    let rect = Rect::new(side.x, side.bottom() - BUTTON, side.w, BUTTON);
    let label = strings.get("ui.business.ticket.back");
    pass.button(WidgetId("business.ticket_back", 0), rect, &label, false, "")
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
        let (cared, room) = business.care_load(registry);
        if cared > 0 {
            let text = fill(
                strings,
                "ui.business.cared",
                &[&cared.to_string(), &room.to_string()],
            );
            let color = if cared > room {
                theme::WARNING
            } else {
                theme::TEXT_SOFT
            };
            column.text(pass, &text, color);
        }
        column.gap();
        let by_hand = business.desk_by_hand();
        let label = strings.get("ui.business.desk_by_hand");
        if column.toggle(pass, WidgetId("business.by_hand", 0), &label, by_hand) {
            actions.push(Action::Issue(Command::SetDeskByHand { on: !by_hand }));
        }
        let mut list = column.rest(0);
        let cards: Vec<finder::Card> = queue
            .iter()
            .map(|ticket| {
                let who = business
                    .client(ticket.client)
                    .map_or("?", |c| c.name.as_str());
                let urgency = if ticket.late || ticket.due <= now {
                    (0, "ui.business.late")
                } else {
                    (1, "ui.find.in_time")
                };
                finder::Card {
                    name: name_of(registry, &ticket.kind).to_owned(),
                    words: who.to_owned(),
                    tags: vec![vec![(urgency.0, strings.get(urgency.1))]],
                    keys: vec![i64::try_from(ticket.due).unwrap_or(i64::MAX)],
                }
            })
            .collect();
        let mut shown = Vec::new();
        if !queue.is_empty() {
            let bar = finder::Bar {
                filters: &finder::names(strings, &["state"]),
                sorts: &[
                    finder::sort(strings, "listed", finder::By::Given),
                    finder::sort(strings, "due_first", finder::By::Low(0)),
                    finder::sort(strings, "name", finder::By::Name),
                ],
            };
            let found = finder::find(
                pass,
                strings,
                &mut self.finds,
                "tickets",
                "business.tickets.find",
                list,
                &bar,
                &cards,
            );
            (shown, list) = (found.shown, found.rest);
            if found.changed {
                pass.scroll_to_top(TICKETS);
            }
        }
        let chosen = self.business.ticket;
        let selected = shown.iter().position(|&i| Some(queue[i].number) == chosen);
        let mut picked = None;
        if queue.is_empty() {
            column.text(pass, &strings.get("ui.business.no_tickets"), theme::TEXT);
        } else {
            picked = pass.list(
                TICKETS,
                list,
                TALL_ROW,
                shown.len(),
                selected.or(Some(usize::MAX)),
                |pass, i, row, _| {
                    let ticket = queue[shown[i]];
                    let who = business
                        .client(ticket.client)
                        .map_or("?", |c| c.name.as_str());
                    let by = strings.get(if business.is_automated(registry, &ticket.kind) {
                        "ui.business.by.tools"
                    } else if ticket.hands_on {
                        "ui.business.by.technician"
                    } else if business.desk_by_hand()
                        && business.staff_power(registry, StaffJob::Support) == 0
                    {
                        "ui.business.by.you"
                    } else {
                        "ui.business.by.desk"
                    });
                    let due = if ticket.late || ticket.due <= now {
                        strings.get("ui.business.late")
                    } else {
                        let left = duration(strings, ticket.due - now);
                        strings.with("ui.business.due_in", &left)
                    };
                    let mut colors = row_colors(selected == Some(i));
                    if ticket.late && selected != Some(i) {
                        colors[1] = theme::WARNING;
                    }
                    let name = name_of(registry, &ticket.kind);
                    let under = format!("{who}, {by}, {due}");
                    tall_row(pass, row, colors, [name, ""], &under);
                },
            );
        }

        if shown.is_empty() && !queue.is_empty() {
            finder::nothing(pass, strings, list);
        }
        let picked = picked.map(|i| queue[shown[i]].number);
        let x = area.x + QUEUE + 4;
        let side = Rect::new(x, area.y, area.right() - x, area.h);
        // The chosen ticket, to be answered, or else how each kind is
        // handled.
        let chosen = picked.or(self.business.ticket);
        self.business.ticket = chosen;
        if let Some(ticket) = queue.iter().find(|t| Some(t.number) == chosen) {
            if answer_panel(pass, strings, world, ticket, side, actions) {
                self.business.ticket = None;
            }
            return;
        }

        // How each kind is handled.
        let mut column = Column::new(side);
        column.text(
            pass,
            &strings.get("ui.business.kinds_help"),
            theme::TEXT_SOFT,
        );
        column.gap();
        let kinds: Vec<&Id> = registry.ticket.keys().collect();
        let cards: Vec<finder::Card> = registry
            .ticket
            .values()
            .map(|entry| {
                let products = entry
                    .spec
                    .products
                    .iter()
                    .map(|&p| (p as i64, super::words::product(strings, p)))
                    .collect();
                finder::Card {
                    name: entry.name.clone(),
                    words: String::new(),
                    tags: vec![products],
                    keys: Vec::new(),
                }
            })
            .collect();
        let bar = finder::Bar {
            filters: &finder::names(strings, &["product"]),
            sorts: &[
                finder::sort(strings, "listed", finder::By::Given),
                finder::sort(strings, "name", finder::By::Name),
            ],
        };
        let rest = column.rest(0);
        let found = finder::find(
            pass,
            strings,
            &mut self.finds,
            "ticket_kinds",
            "business.kinds.find",
            rest,
            &bar,
            &cards,
        );
        let (shown, rest) = (found.shown, found.rest);
        if found.changed {
            pass.scroll_to_top(KINDS);
        }
        let mut pressed = Vec::new();
        pass.list(
            KINDS,
            rest,
            BUTTON + 2,
            shown.len(),
            None,
            |pass, i, row, _| {
                let i = shown[i];
                let id = kinds[i];
                let Some(entry) = registry.ticket.get(id) else {
                    return;
                };
                let auto_x = row.right() - 80;
                let priority_x = auto_x - 56;
                let pin_x = priority_x - PIN_W - 2;
                let name = pass.font().fit(&entry.name, pin_x - row.x - 6);
                pass.text(row.x + 3, row.y + 5, &name, theme::TEXT);

                // Who it goes to first.
                let pin = business.pin(id);
                let rect = Rect::new(pin_x, row.y + 1, PIN_W, BUTTON);
                let who = assignee_words(strings, registry, business, pin);
                let label = pass.font().fit(&who, PIN_W - 6);
                let tip = fill(
                    strings,
                    "ui.ops.pin_help",
                    &[&who, &(PIN_WAIT_MINUTES / 60).to_string()],
                );
                let button = WidgetId("business.pin", i as u32);
                if pass.button(button, rect, &label, pin != Assignee::Anyone, &tip) {
                    let jobs = [
                        StaffJob::Support,
                        StaffJob::NightSupport,
                        StaffJob::Technician,
                    ];
                    pressed.push(Command::PinTickets {
                        kind: id.clone(),
                        to: next_assignee(registry, business, pin, &jobs),
                    });
                }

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
                let on = business.bought_automation(id);
                let rect = Rect::new(auto_x, row.y + 1, 78, BUTTON);
                match world.game.level_of(opendc_sim::Skill::Chores) {
                    Complexity::Technician => {
                        let text = strings.get("ui.business.automate_free");
                        pass.text(auto_x + 3, row.y + 5, &text, theme::MONEY);
                        return;
                    }
                    Complexity::Expert => {
                        let text = strings.get("ui.business.automate_none");
                        pass.text(auto_x + 3, row.y + 5, &text, theme::TEXT_SOFT);
                        return;
                    }
                    Complexity::Engineer => {}
                }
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
