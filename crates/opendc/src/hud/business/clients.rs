//! Who has bought what, how they feel about it and what they are waiting for.

use opendc_data::defs::ProductKind;
use opendc_render::Rgba;
use opendc_sim::Command;
use opendc_sim::business::{Client, ClientState, Waiting};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::{BUTTON, TALL_ROW, command_button, words};
use crate::catalog::{bandwidth, money};
use crate::gear::label_of;
use crate::hud::column::Column;
use crate::hud::servers::{row_colors, tall_row};
use crate::hud::words::{duration, fill, name_of};
use crate::hud::{Action, Hud, World, text_area, wrapped};
use crate::strings::Strings;

const LIST: i32 = 300;
const CLIENTS: WidgetId = WidgetId("business.clients", 0);
const ABOUT: WidgetId = WidgetId("business.client", 0);

/// Where a client stands, in a few words, and whether it needs a look.
fn standing(world: &World<'_>, strings: &Strings, client: &Client) -> (String, bool) {
    match client.state {
        ClientState::Requested => (strings.get("ui.business.state.requested"), true),
        ClientState::Setup => match client.waiting {
            Some(waiting) => (strings.get(waiting_key(waiting)), true),
            None if client.terms.product == ProductKind::Colo => {
                let plant = world.game.plant();
                let here = plant.client_gear(client.number).next().is_some();
                let key = if here {
                    "ui.business.state.racking"
                } else {
                    "ui.business.state.shipping"
                };
                (strings.get(key), false)
            }
            None => (strings.get("ui.business.state.setup"), false),
        },
        ClientState::Active => {
            if client.slow_now {
                (strings.get("ui.business.state.slow"), true)
            } else {
                let mood = words::mood(strings, client.satisfaction);
                (mood, client.satisfaction < 500)
            }
        }
    }
}

fn waiting_key(waiting: Waiting) -> &'static str {
    match waiting {
        Waiting::Outlet => "ui.business.waiting.outlet",
        Waiting::SwitchPort => "ui.business.waiting.switch_port",
        Waiting::Funds => "ui.business.waiting.funds",
    }
}

fn about(world: &World<'_>, strings: &Strings, client: &Client) -> Vec<(String, bool)> {
    let business = world.game.business();
    let mut lines = Vec::new();
    let segment = name_of(world.registry, &client.segment);
    lines.push((segment.to_owned(), false));
    let months = client.months.to_string();
    lines.push((
        fill(
            strings,
            "ui.business.pays",
            &[&money(client.price_today()), &months],
        ),
        false,
    ));
    lines.push((
        words::size(strings, client.terms.product, &client.terms.size),
        false,
    ));
    for id in &client.addons {
        lines.push((format!("+ {}", name_of(world.registry, id)), false));
    }
    let (state, warn) = standing(world, strings, client);
    lines.push((state, warn));
    let since = client.since.to_string();
    lines.push((strings.with("ui.business.since", &since), false));
    if client.state == ClientState::Active {
        let days = client.renews_day.saturating_sub(business.day()).to_string();
        lines.push((strings.with("ui.business.renews_in", &days), false));
        if client.down_minutes > 0 {
            let down = duration(strings, client.down_minutes.into());
            lines.push((strings.with("ui.business.down_today", &down), true));
        }
        if client.slow_hours > 0 {
            let hours = client.slow_hours.to_string();
            lines.push((strings.with("ui.business.slow_today", &hours), true));
        }
        let sent = words::gigabytes(client.month_traffic_mb / 1000);
        lines.push((strings.with("ui.business.traffic_month", &sent), false));
        let commit = client.terms.size.commit_mbps;
        if commit > 0 {
            let mbps = client.percentile_95().div_ceil(1000);
            let line = fill(
                strings,
                "ui.business.percentile_month",
                &[&bandwidth(mbps.into()), &bandwidth(commit.into())],
            );
            lines.push((line, mbps > commit));
        }
    }
    if let Some(host) = client.host {
        let name = label_of(strings, world.game, host);
        lines.push((strings.with("ui.business.runs_on", &name), false));
    }
    if let Some((backup, ..)) = client.backup {
        let name = label_of(strings, world.game, backup);
        lines.push((strings.with("ui.business.backup_on", &name), false));
    }
    for span in &client.spans {
        let rack = label_of(strings, world.game, span.rack);
        let top = u32::from(span.unit) + u32::from(span.units) - 1;
        lines.push((
            fill(
                strings,
                "ui.business.space",
                &[&rack, &span.unit.to_string(), &top.to_string()],
            ),
            false,
        ));
    }
    lines
}

impl Hud {
    pub(super) fn clients_tab(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let business = world.game.business();
        let state = &mut self.business;
        let mut clients: Vec<&Client> = business.clients().collect();
        // Those waiting on the player come first, then the newest.
        clients.sort_by_key(|c| (c.state, std::cmp::Reverse(c.number)));
        if clients.is_empty() {
            let mut column = Column::new(area);
            column.text(
                pass,
                &strings.get("ui.business.no_clients"),
                theme::TEXT_SOFT,
            );
            return;
        }
        if state.client.is_none_or(|n| business.client(n).is_none()) {
            state.client = Some(clients[0].number);
        }
        let chosen = state.client;
        let selected = clients.iter().position(|c| Some(c.number) == chosen);
        let list = Rect::new(area.x, area.y, LIST, area.h);
        let clicked = pass.list(
            CLIENTS,
            list,
            TALL_ROW,
            clients.len(),
            selected,
            |pass, i, row, _| {
                let client = clients[i];
                let picked = selected == Some(i);
                let mut colors: [Rgba; 2] = row_colors(picked);
                let (state, warn) = standing(world, strings, client);
                if warn && !picked {
                    colors[1] = theme::WARNING;
                }
                let price = money(client.price_today());
                let under = format!("{}: {state}", client.terms.name);
                tall_row(pass, row, colors, [&client.name, &price], &under);
            },
        );
        if let Some(i) = clicked {
            state.client = Some(clients[i].number);
            state.ending = None;
            pass.scroll_to_top(ABOUT);
        }
        let Some(client) = state.client.and_then(|n| business.client(n)) else {
            return;
        };
        let x = list.right() + 4;
        let side = Rect::new(x, area.y, area.right() - x, area.h);
        let buttons = 2 * (BUTTON + 2);
        let text = Rect::new(side.x, side.y, side.w, side.h - buttons);
        let mut rows = Vec::new();
        wrapped(pass, text, &client.name, theme::HEADING, &mut rows);
        wrapped(pass, text, &client.terms.name, theme::TEXT, &mut rows);
        for (line, warn) in about(world, strings, client) {
            let color = if warn { theme::WARNING } else { theme::TEXT };
            wrapped(pass, text, &line, color, &mut rows);
        }
        text_area(pass, ABOUT, text, &rows);

        let number = client.number;
        let first = Rect::new(side.x, text.bottom() + 2, side.w, BUTTON);
        let second = Rect::new(side.x, first.bottom() + 2, side.w, BUTTON);
        if client.state == ClientState::Requested {
            for (i, (rect, key, accept)) in [
                (first, "ui.business.accept", true),
                (second, "ui.business.decline", false),
            ]
            .into_iter()
            .enumerate()
            {
                command_button(
                    pass,
                    strings,
                    world,
                    (WidgetId("business.answer", i as u32), rect),
                    &strings.get(key),
                    Command::AnswerRequest {
                        client: number,
                        accept,
                    },
                    actions,
                );
            }
            return;
        }
        let armed = state.ending == Some(number);
        let key = if armed {
            "ui.business.end_sure"
        } else {
            "ui.business.end"
        };
        let tip = strings.get("ui.business.end_help");
        let id = WidgetId("business.end", 0);
        if pass.button(id, second, &strings.get(key), armed, &tip) {
            if armed {
                actions.push(Action::Issue(Command::DropClient { client: number }));
                state.ending = None;
            } else {
                state.ending = Some(number);
            }
        }
    }
}
