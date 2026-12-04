//! The utilities window: providers, their plans and the company's connections.

use opendc_data::defs::{Service, UtilityPlan};
use opendc_data::{Id, Registry};
use opendc_render::Rgba;
use opendc_sim::campus::Hookup;
use opendc_sim::{Command, CommandError, GameState, Money, TICKS_PER_DAY};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::finder;
use super::servers::action_button;
use super::{Action, Hud, Screen, World, text_area, wrapped};
use crate::catalog::{bandwidth, money};
use crate::locale::fine_price;
use crate::strings::Strings;
use crate::tools::Tool;

const PLANS: WidgetId = WidgetId("utilities.plans", 0);
const CONNECTIONS: WidgetId = WidgetId("utilities.connections", 0);
const DETAILS: WidgetId = WidgetId("utilities.details", 0);
const CHANGES: WidgetId = WidgetId("utilities.changes", 0);
const LIST_WIDTH: i32 = 206;
const TALL_ROW: i32 = 22;
const BUTTON: i32 = 16;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Power,
    Internet,
    Water,
    Connections,
}

impl UtilitiesState {
    /// Shows one connection on the connections tab.
    pub fn select(&mut self, number: u32) {
        self.tab = Tab::Connections;
        self.connection = Some(number);
    }
}

#[derive(Default)]
pub struct UtilitiesState {
    pub tab: Tab,
    /// The chosen plan on the power, internet and water tabs.
    chosen: [usize; 3],
    /// The chosen connection, by its number.
    connection: Option<u32>,
    /// Whether changes of plan are to be hurried.
    express: bool,
    /// What is in the name box, and for which connection.
    name: String,
    name_for: Option<u32>,
}

/// Plans for a service, by provider and then capacity.
pub fn plans(registry: &Registry, service: Service) -> Vec<Id> {
    let mut found: Vec<_> = registry
        .utility_plan
        .iter()
        .filter(|(_, e)| e.spec.service == service)
        .collect();
    found.sort_by_key(|(id, e)| (e.spec.provider.clone(), e.spec.capacity, (*id).clone()));
    found.into_iter().map(|(id, _)| id.clone()).collect()
}

pub fn capacity(service: Service, amount: u64) -> String {
    match service {
        Service::Power => format!("{amount} kW"),
        Service::Internet => bandwidth(amount),
        Service::Water => format!("{amount} L/min"),
    }
}

fn percent(hundredths: u16) -> String {
    format!("{}.{:02}%", hundredths / 100, hundredths % 100)
}

/// Whole days of waiting left, rounded up.
fn days_left(game: &GameState, ready_tick: u64) -> u64 {
    ready_tick
        .saturating_sub(game.tick())
        .div_ceil(u64::from(TICKS_PER_DAY))
}

fn days(strings: &Strings, count: u64) -> String {
    let key = if count == 1 {
        "ui.utilities.one_day"
    } else {
        "ui.utilities.days"
    };
    strings.with(key, &count.to_string())
}

/// A charge or a refund, in words.
pub fn charge(strings: &Strings, cost: Money) -> String {
    if cost > Money::ZERO {
        strings.with("ui.cost.pay", &money(cost))
    } else if cost < Money::ZERO {
        strings.with("ui.cost.refund", &money(Money::ZERO.minus(cost)))
    } else {
        strings.get("ui.cost.free")
    }
}

struct Names<'a> {
    provider: &'a str,
    plan: &'a str,
}

fn names<'a>(registry: &'a Registry, id: &'a Id) -> Names<'a> {
    let entry = registry.utility_plan.get(id);
    let provider = entry
        .and_then(|e| registry.provider.get(&e.spec.provider))
        .map_or("?", |p| p.name.as_str());
    Names {
        provider,
        plan: entry.map_or(id.as_str(), |e| e.name.as_str()),
    }
}

/// One row of a list, with a heading and a line under it.
fn tall_row(pass: &mut Pass<'_>, row: Rect, selected: bool, top: &str, left: &str, right: &str) {
    let color = |normal: Rgba| if selected { theme::TEXT_LIGHT } else { normal };
    let top = pass.font().fit(top, row.w - 6);
    pass.text(row.x + 3, row.y + 3, &top, color(theme::TEXT));
    let right_width = pass.font().width(right);
    let left = pass.font().fit(left, row.w - right_width - 12);
    pass.text(row.x + 3, row.y + 13, &left, color(theme::TEXT_SOFT));
    pass.text(
        row.right() - right_width - 3,
        row.y + 13,
        right,
        color(theme::TEXT_SOFT),
    );
}

impl Hud {
    pub(super) fn utilities_window(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        actions: &mut Vec<Action>,
    ) {
        let title = self.strings.get("ui.window.utilities");
        let area = pass.window(Screen::Utilities.id(), &title, theme::TITLE_BLUE);

        let tabs = [
            (Tab::Power, "ui.utilities.power"),
            (Tab::Internet, "ui.utilities.internet"),
            (Tab::Water, "ui.utilities.water"),
            (Tab::Connections, "ui.utilities.connections"),
        ];
        for (i, (tab, label)) in tabs.into_iter().enumerate() {
            let rect = Rect::new(area.x + 82 * i as i32, area.y, 80, BUTTON);
            let label = self.strings.get(label);
            let on = self.utilities.tab == tab;
            if pass.button(WidgetId("utilities.tab", i as u32), rect, &label, on, "") && !on {
                self.utilities.tab = tab;
                pass.scroll_to_top(DETAILS);
            }
        }

        let campus = world.game.campus();
        let supply = [Service::Power, Service::Internet, Service::Water]
            .map(|s| capacity(s, campus.capacity(s)));
        let summary = self
            .strings
            .get("ui.utilities.summary")
            .replacen("{}", &supply[0], 1)
            .replacen("{}", &supply[1], 1)
            .replacen("{}", &supply[2], 1)
            .replacen("{}", &money(campus.monthly_fees()), 1);
        pass.text(area.x + 3, area.bottom() - 8, &summary, theme::HEADING);

        let list = Rect::new(area.x, area.y + 19, LIST_WIDTH, area.h - 31);
        let details = Rect::new(
            list.right() + 4,
            list.y,
            area.right() - list.right() - 4,
            list.h,
        );
        match self.utilities.tab {
            Tab::Power => self.plan_tab(pass, world, Service::Power, list, details, actions),
            Tab::Internet => self.plan_tab(pass, world, Service::Internet, list, details, actions),
            Tab::Water => self.plan_tab(pass, world, Service::Water, list, details, actions),
            Tab::Connections => self.connection_tab(pass, world, list, details, actions),
        }
    }

    fn plan_tab(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        service: Service,
        list: Rect,
        details: Rect,
        actions: &mut Vec<Action>,
    ) {
        let registry = world.registry;
        let slot = match service {
            Service::Power => 0,
            Service::Internet => 1,
            Service::Water => 2,
        };
        let ids = plans(registry, service);
        let mut chosen = self.utilities.chosen[slot].min(ids.len().saturating_sub(1));
        let id = WidgetId(PLANS.0, slot as u32);
        let cards: Vec<finder::Card> = ids
            .iter()
            .map(|id| {
                let named = names(registry, id);
                let spec = &registry.utility_plan[id].spec;
                finder::Card {
                    name: format!("{} {}", named.provider, named.plan),
                    words: capacity(service, u64::from(spec.capacity)),
                    tags: vec![vec![(0, named.provider.to_owned())]],
                    keys: vec![
                        spec.monthly_fee,
                        spec.capacity.into(),
                        spec.uptime_bps.into(),
                    ],
                }
            })
            .collect();
        let bar = finder::Bar {
            filters: &finder::names(&self.strings, &["provider"]),
            sorts: &[
                finder::sort(&self.strings, "listed", finder::By::Given),
                finder::sort(&self.strings, "cheapest", finder::By::Low(0)),
                finder::sort(&self.strings, "biggest", finder::By::High(1)),
                finder::sort(&self.strings, "dependable", finder::By::High(2)),
            ],
        };
        let (name, widget) = match service {
            Service::Power => ("utilities.power", "utilities.find.power"),
            Service::Internet => ("utilities.internet", "utilities.find.internet"),
            Service::Water => ("utilities.water", "utilities.find.water"),
        };
        let found = finder::find(
            pass,
            &self.strings,
            &mut self.finds,
            name,
            widget,
            list,
            &bar,
            &cards,
        );
        let (shown, list) = (found.shown, found.rest);
        if found.changed {
            pass.scroll_to_top(id);
            chosen = finder::keep(chosen, shown.iter().copied());
            self.utilities.chosen[slot] = chosen;
        }
        let at = shown.iter().position(|&i| i == chosen);
        let clicked = pass.list(
            id,
            list,
            TALL_ROW,
            shown.len(),
            Some(at.unwrap_or(usize::MAX)),
            |pass, i, row, _| {
                let i = shown[i];
                let named = names(registry, &ids[i]);
                let spec = &registry.utility_plan[&ids[i]].spec;
                let size = capacity(service, u64::from(spec.capacity));
                tall_row(pass, row, i == chosen, named.provider, named.plan, &size);
            },
        );
        if shown.is_empty() {
            finder::nothing(pass, &self.strings, list);
        }
        if let Some(index) = clicked.map(|i| shown[i]) {
            self.utilities.chosen[slot] = index;
            pass.scroll_to_top(DETAILS);
        }
        let Some(id) = ids.get(self.utilities.chosen[slot].min(ids.len().saturating_sub(1))) else {
            return;
        };
        let entry = &registry.utility_plan[id];
        let plan: &UtilityPlan = &entry.spec;
        let express = plan.express_fee.zip(plan.express_days);

        let buttons = if express.is_some() { 2 } else { 1 };
        let text = Rect::new(
            details.x,
            details.y,
            details.w,
            details.h - buttons * (BUTTON + 2),
        );
        let strings = &self.strings;
        let named = names(registry, id);
        let mut rows = Vec::new();
        let heading = format!("{} - {}", named.provider, named.plan);
        wrapped(pass, text, &heading, theme::HEADING, &mut rows);
        let line = |key: &str, value: String| format!("{}: {value}", strings.get(key));
        let mut facts = vec![
            line(
                "ui.utilities.capacity",
                capacity(service, u64::from(plan.capacity)),
            ),
            line(
                "ui.utilities.install_fee",
                money(Money::from_units(plan.install_fee)),
            ),
            line(
                "ui.utilities.trench_fee",
                money(Money::from_units(plan.trench_fee)),
            ),
            line(
                "ui.utilities.monthly_fee",
                money(Money::from_units(plan.monthly_fee)),
            ),
        ];
        if service == Service::Power {
            facts.push(line(
                "ui.utilities.energy",
                fine_price(plan.kwh_price_mills),
            ));
        }
        if service == Service::Water {
            facts.push(line(
                "ui.utilities.water_price",
                money(Money::from_cents(plan.m3_price_cents.into())),
            ));
        }
        facts.push(line("ui.utilities.uptime", percent(plan.uptime_bps)));
        if plan.needs_transformer {
            facts.push(strings.get("ui.utilities.needs_transformer"));
        }
        if express.is_none() {
            facts.push(strings.get("ui.utilities.no_express"));
        }
        for fact in facts {
            wrapped(pass, text, &fact, theme::TEXT, &mut rows);
        }
        let about = registry
            .provider
            .get(&plan.provider)
            .map_or("", |p| p.description.as_str());
        for description in [entry.description.as_str(), about] {
            if !description.is_empty() {
                rows.push((String::new(), theme::TEXT));
                wrapped(pass, text, description, theme::TEXT_SOFT, &mut rows);
            }
        }
        let from = strings.with("ui.from_mod", registry.mod_of(id));
        wrapped(pass, text, &from, theme::TEXT_SOFT, &mut rows);
        text_area(pass, DETAILS, text, &rows);

        let mut offers = vec![(
            false,
            strings.with(
                "ui.utilities.order",
                &days(strings, u64::from(plan.install_days)),
            ),
        )];
        if let Some((fee, wait)) = express {
            let label = strings
                .get("ui.utilities.order_express")
                .replacen("{}", &days(strings, u64::from(wait)), 1)
                .replacen("{}", &money(Money::from_units(fee)), 1);
            offers.push((true, label));
        }
        let tip = strings.get("ui.utilities.order_tip");
        for (i, (express, label)) in offers.into_iter().enumerate() {
            let y = text.bottom() + 2 + i as i32 * (BUTTON + 2);
            let rect = Rect::new(details.x, y, details.w, BUTTON);
            if pass.button(
                WidgetId("utilities.order", i as u32),
                rect,
                &label,
                false,
                &tip,
            ) {
                actions.push(Action::PickTool(Some(Tool::Hookup {
                    plan: id.clone(),
                    express,
                })));
                actions.push(Action::Close(Screen::Utilities));
            }
        }
    }

    fn connection_tab(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        list: Rect,
        details: Rect,
        actions: &mut Vec<Action>,
    ) {
        let (registry, game) = (world.registry, world.game);
        let strings = &self.strings;
        let hookups: Vec<(u32, &Hookup)> = game.campus().hookups().collect();
        if hookups.is_empty() {
            let mut rows = Vec::new();
            let none = strings.get("ui.utilities.none");
            wrapped(pass, details, &none, theme::TEXT_SOFT, &mut rows);
            text_area(pass, DETAILS, details, &rows);
            pass.list(CONNECTIONS, list, TALL_ROW, 0, None, |_, _, _, _| {});
            return;
        }
        let down: Vec<u32> = hookups
            .iter()
            .map(|h| h.0)
            .filter(|&n| game.campus().line_down(n))
            .collect();
        let status = |number: u32, hookup: &Hookup| match (&hookup.active, &hookup.pending) {
            (_, None) if game.grid().is_cut(number) => strings.get("ui.utilities.cut"),
            (_, None) if down.contains(&number) => strings.get("ui.utilities.down"),
            (_, None) => strings.get("ui.utilities.in_service"),
            (active, Some(order)) => {
                let key = if active.is_some() {
                    "ui.utilities.changing"
                } else {
                    "ui.utilities.installing"
                };
                strings.with(key, &days(strings, days_left(game, order.ready_tick)))
            }
        };
        let chosen = self
            .utilities
            .connection
            .and_then(|n| hookups.iter().position(|h| h.0 == n))
            .unwrap_or(0);
        let clicked = pass.list(
            CONNECTIONS,
            list,
            TALL_ROW,
            hookups.len(),
            Some(chosen),
            |pass, i, row, _| {
                let hookup = hookups[i].1;
                let subscription = hookup.subscription();
                let named = names(registry, &subscription.plan);
                let size = capacity(subscription.service, u64::from(subscription.capacity));
                let title = match game.style().box_name(hookups[i].0) {
                    Some(own) => own,
                    None => named.provider,
                };
                tall_row(
                    pass,
                    row,
                    i == chosen,
                    title,
                    &status(hookups[i].0, hookup),
                    &size,
                );
            },
        );
        if let Some(index) = clicked {
            self.utilities.connection = Some(hookups[index].0);
            pass.scroll_to_top(DETAILS);
            pass.scroll_to_top(CHANGES);
        }
        let (number, hookup) = hookups[clicked.unwrap_or(chosen)];
        let current = hookup.subscription();

        // Other plans this connection could move to.
        let provider = registry
            .utility_plan
            .get(&current.plan)
            .map(|e| &e.spec.provider);
        let others: Vec<Id> = if hookup.pending.is_none() {
            plans(registry, current.service)
                .into_iter()
                .filter(|id| *id != current.plan)
                .filter(|id| Some(&registry.utility_plan[id].spec.provider) == provider)
                .collect()
        } else {
            Vec::new()
        };
        let can_hurry = others
            .iter()
            .any(|id| registry.utility_plan[id].spec.express_days.is_some());
        let express = self.utilities.express && can_hurry;

        let change_rows = others.len().min(3) as i32;
        // A row to move the connection, and one to end it.
        let mut below = 2 * (BUTTON + 2);
        if change_rows > 0 {
            below += change_rows * BUTTON + 2 + 11;
        }
        // The player's name for it.
        let kept = game.style().box_name(number).unwrap_or_default().to_owned();
        let state = &mut self.utilities;
        if state.name_for != Some(number) {
            state.name_for = Some(number);
            state.name.clone_from(&kept);
        }
        let field = Rect::new(details.x, details.y, details.w, BUTTON);
        let tip = strings.get("ui.utilities.name.help");
        let typing = pass.text_field(
            WidgetId("utilities.name", 0),
            field,
            &mut state.name,
            opendc_sim::MAX_NAME_CHARS,
            &tip,
        );
        if !typing && state.name != kept {
            let name = state.name.trim().to_owned();
            let change = opendc_sim::style::StyleChange::BoxName {
                hookup: number,
                name,
            };
            actions.push(Action::Issue(Command::Style(change)));
        }
        let top = BUTTON + 4;
        let text = Rect::new(
            details.x,
            details.y + top,
            details.w,
            details.h - below - top,
        );
        let named = names(registry, &current.plan);
        let mut rows = Vec::new();
        let heading = format!("{} - {}", named.provider, named.plan);
        wrapped(pass, text, &heading, theme::HEADING, &mut rows);
        let line = |key: &str, value: String| format!("{}: {value}", strings.get(key));
        let mut facts = vec![
            status(number, hookup),
            line(
                "ui.utilities.capacity",
                capacity(current.service, u64::from(current.capacity)),
            ),
            line("ui.utilities.monthly_fee", money(current.monthly_fee)),
            line("ui.utilities.trench", hookup.trench().to_string()),
        ];
        if let (Some(_), Some(order)) = (&hookup.active, &hookup.pending) {
            let next = names(registry, &order.subscription.plan);
            facts.push(line("ui.utilities.next_plan", next.plan.to_owned()));
        }
        for fact in facts {
            wrapped(pass, text, &fact, theme::TEXT, &mut rows);
        }
        text_area(pass, DETAILS, text, &rows);

        let mut y = text.bottom() + 2;
        if change_rows > 0 {
            pass.text(
                details.x + 3,
                y + 2,
                &strings.get("ui.utilities.switch_to"),
                theme::TEXT,
            );
            if can_hurry {
                let rect = Rect::new(details.right() - 90, y - 1, 90, 11);
                let label = strings.get("ui.utilities.express");
                if pass.button(WidgetId("utilities.express", 0), rect, &label, express, "") {
                    self.utilities.express = !express;
                }
            }
            y += 11;
            let area = Rect::new(details.x, y, details.w, change_rows * BUTTON + 2);
            let changes: Vec<(Command, String, bool)> = others
                .iter()
                .map(|id| {
                    let plan = &registry.utility_plan[id].spec;
                    let hurry = express && plan.express_days.is_some();
                    let command = Command::ChangeHookup {
                        hookup: number,
                        plan: id.clone(),
                        express: hurry,
                    };
                    let quote = game.quote(registry, &command);
                    let wait = match plan.express_days {
                        Some(wait) if hurry => wait,
                        _ => plan.install_days,
                    };
                    let size = capacity(plan.service, u64::from(plan.capacity));
                    let cost = match quote.error {
                        Some(error) if quote.cost == Money::ZERO => strings.get(error.key()),
                        _ => charge(strings, quote.cost),
                    };
                    let label = format!("{size}, {}: {cost}", days(strings, u64::from(wait)));
                    (command, label, quote.error.is_none())
                })
                .collect();
            let clicked = pass.list(
                CHANGES,
                area,
                BUTTON,
                changes.len(),
                None,
                |pass, i, row, over| {
                    let (_, label, allowed) = &changes[i];
                    let face = if over { theme::FACE_HOVER } else { theme::FACE };
                    pass.bevel(row, face, true);
                    let color = if *allowed {
                        theme::TEXT
                    } else {
                        theme::WARNING
                    };
                    let label = pass.font().fit(label, row.w - 6);
                    pass.text(row.x + 4, row.y + 5, &label, color);
                },
            );
            if let Some(index) = clicked {
                actions.push(Action::Issue(changes[index].0.clone()));
            }
            y = area.bottom() + 2;
        }

        let changing = hookup.active.is_some() && hookup.pending.is_some();
        let rect = Rect::new(details.x, y, details.w - 1, BUTTON);
        let tip = if changing {
            strings.get("error.hookup_busy")
        } else if hookup.active.is_some() {
            strings.get("ui.utilities.move_live_tip")
        } else {
            strings.get("ui.utilities.move_tip")
        };
        let text = strings.get("ui.utilities.move");
        let id = WidgetId("utilities.move", 0);
        if action_button(pass, id, rect, &text, !changing, &tip) {
            actions.push(Action::PickTool(Some(Tool::MoveHookup { hookup: number })));
            actions.push(Action::Close(Screen::Utilities));
        }
        y += BUTTON + 2;
        let mut ends = Vec::new();
        if changing {
            ends.push((
                "ui.utilities.cancel_change",
                Command::CancelHookupChange { hookup: number },
            ));
        }
        let remove = if hookup.active.is_some() {
            "ui.utilities.disconnect"
        } else {
            "ui.utilities.cancel_order"
        };
        ends.push((remove, Command::RemoveHookup { hookup: number }));
        let width = details.w / ends.len() as i32;
        for (i, (key, command)) in ends.into_iter().enumerate() {
            let quote = game.quote(registry, &command);
            let label = format!("{} ({})", strings.get(key), charge(strings, quote.cost));
            let rect = Rect::new(details.x + i as i32 * width, y, width - 1, BUTTON);
            // A connection with cables on it cannot go.
            let blocked = quote.error == Some(CommandError::CablesThere);
            let tip = if blocked {
                strings.get("ui.utilities.unplug_first")
            } else {
                String::new()
            };
            let id = WidgetId("utilities.end", i as u32);
            if action_button(pass, id, rect, &label, !blocked, &tip) {
                actions.push(Action::Issue(command));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_are_shown_with_the_digits_that_matter() {
        assert_eq!(percent(9995), "99.95%");
        assert_eq!(percent(9900), "99.00%");
        assert_eq!(capacity(Service::Internet, 2500), "2.5 Gb/s");
    }
}
