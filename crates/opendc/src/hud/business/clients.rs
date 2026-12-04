//! Who has bought what, how they feel about it and what they are waiting for.

use opendc_data::defs::ProductKind;
use opendc_render::Rgba;
use opendc_sim::business::{
    AUTO_SUSPEND_FEE, AUTO_SUSPEND_MONTHLY, AUTO_SUSPEND_MOST_MONTHS, Approval, ApprovalMode,
    Client, ClientState, FILTER_FEE_CENTS_A_DAY, WAIT_DAYS, Waiting,
};
use opendc_sim::plant::{SHARED_VLAN, VlanPurpose};
use opendc_sim::{Command, Complexity, Money, Skill};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::{BUTTON, TALL_ROW, command_button, refusal, words};
use crate::catalog::{bandwidth, money};
use crate::gear::label_of;
use crate::hud::column::Column;
use crate::hud::finder;
use crate::hud::servers::{action_button, row_colors, tall_row};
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
        ClientState::Suspended => (strings.get("ui.business.state.suspended"), true),
        ClientState::Active => {
            if client.arrears.is_some() {
                (strings.get("ui.business.state.late"), true)
            } else if client.slow_now {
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
    if client.kept_apart() && world.game.level_of(Skill::Network) != Complexity::Technician {
        let plant = world.game.plant();
        let vlan =
            crate::hud::rack::vlans::label(strings, plant, client.vlan.unwrap_or(SHARED_VLAN));
        lines.push((strings.with("ui.vlan.in", &vlan), false));
        if let Some(attack) = business.attack().filter(|a| a.client == client.number) {
            let network = world.game.network(world.registry);
            let path =
                business.filtering_of(world.game.plant(), world.registry, &network, client.number);
            let size = bandwidth(attack.mbps.into());
            lines.push((strings.with("ui.security.attacked", &size), true));
            let held = fill(strings, "ui.security.path", &[&bandwidth(path), &size]);
            lines.push((held, false));
            if attack.null_route {
                lines.push((strings.get("ui.security.null_route"), true));
            }
        }
        if let Some((_, days)) = business.abuse().find(|&(c, _)| c == client.number) {
            let left = u8::saturating_sub(opendc_sim::business::ABUSE_DAYS, days);
            lines.push((strings.with("ui.security.abuse", &left.to_string()), true));
        }
        if business.is_filtered(client.number) {
            lines.push((strings.get("ui.security.filtered"), false));
        }
        if business.leaking(client.number) {
            lines.push((strings.get("ui.vlan.leaking"), true));
        }
    }
    if let Some(arrears) = client.arrears {
        let days = arrears.days.to_string();
        let owed = fill(strings, "ui.business.owes", &[&money(arrears.owed), &days]);
        lines.push((owed, true));
        if arrears.fees > Money::ZERO {
            let fees = strings.with("ui.business.owes_fees", &money(arrears.fees));
            lines.push((fees, false));
        }
        let key = if client.state == ClientState::Suspended {
            "ui.business.fee_running"
        } else {
            "ui.business.fee_if_suspended"
        };
        lines.push((strings.with(key, &money(client.late_fee())), false));
    }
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

/// The tool that cuts late clients off by itself, along the foot of the tab.
/// Returns the room left above it.
fn auto_suspend_row(
    pass: &mut Pass<'_>,
    strings: &Strings,
    world: &World<'_>,
    area: Rect,
    actions: &mut Vec<Action>,
) -> Rect {
    let chosen = world.game.business().auto_suspend();
    let y = area.bottom() - BUTTON;
    let label = strings.get("ui.business.auto_suspend");
    pass.text(area.x + 2, y + 4, &label, theme::TEXT);
    let mut x = area.x + pass.font().width(&label) + 8;
    let fee = money(AUTO_SUSPEND_FEE);
    let monthly = money(AUTO_SUSPEND_MONTHLY);
    let help = fill(strings, "ui.business.auto_suspend.help", &[&fee, &monthly]);
    let months = (1..=AUTO_SUSPEND_MOST_MONTHS).map(Some);
    for (i, choice) in std::iter::once(None).chain(months).enumerate() {
        let (text, width) = match choice {
            None => (strings.get("ui.business.auto_suspend.off"), 40),
            Some(1) => (strings.get("ui.business.auto_suspend.one"), 62),
            Some(n) => (
                strings.with("ui.business.auto_suspend.months", &n.to_string()),
                62,
            ),
        };
        let rect = Rect::new(x, y, width, BUTTON);
        x += width + 2;
        let id = WidgetId("business.auto_suspend", i as u32);
        if pass.button(id, rect, &text, choice == chosen, &help) && choice != chosen {
            actions.push(Action::Issue(Command::SetAutoSuspend { months: choice }));
        }
    }
    let cost = if chosen.is_some() {
        strings.with("ui.business.auto_suspend.costs", &monthly)
    } else {
        fill(strings, "ui.business.auto_suspend.price", &[&fee, &monthly])
    };
    pass.text(x + 6, y + 4, &cost, theme::TEXT_SOFT);
    Rect::new(area.x, area.y, area.w, area.h - BUTTON - 4)
}

/// How new orders are answered, along the head of the tab. Returns the room
/// left below it.
fn approval_rows(
    pass: &mut Pass<'_>,
    strings: &Strings,
    world: &World<'_>,
    area: Rect,
    actions: &mut Vec<Action>,
) -> Rect {
    let now = *world.game.business().approval();
    let mut y = area.y;
    let put = |pass: &mut Pass<'_>, y: i32, key: &str| -> i32 {
        let label = strings.get(key);
        pass.text(area.x + 2, y + 4, &label, theme::TEXT);
        area.x + pass.font().width(&label) + 8
    };
    let mut x = put(pass, y, "ui.business.approval");
    let modes = [
        (ApprovalMode::Auto, "ui.business.approval.auto"),
        (ApprovalMode::Manual, "ui.business.approval.manual"),
        (ApprovalMode::Rules, "ui.business.approval.rules"),
    ];
    for (i, (mode, key)) in modes.into_iter().enumerate() {
        let text = strings.get(key);
        let rect = Rect::new(x, y, 96, BUTTON);
        x += 98;
        let tip = strings.get(&format!("{key}.help"));
        let id = WidgetId("business.approval.mode", i as u32);
        if pass.button(id, rect, &text, now.mode == mode, &tip) && now.mode != mode {
            let approval = Approval { mode, ..now };
            actions.push(Action::Issue(Command::SetApproval { approval }));
        }
    }
    let waiting = world
        .game
        .business()
        .clients()
        .filter(|c| c.state == ClientState::Requested)
        .count();
    if waiting > 0 {
        let text = strings.with("ui.business.approval.waiting", &waiting.to_string());
        pass.text(x + 6, y + 4, &text, theme::WARNING);
    }
    y += BUTTON + 2;
    // How long an order waits is set in every mode but "everything at once".
    let x = put(pass, y, "ui.business.approval.wait");
    let wait = now.wait_days;
    for (i, (sign, to)) in [
        ("-", wait.saturating_sub(1).max(WAIT_DAYS.0)),
        ("+", (wait + 1).min(WAIT_DAYS.1)),
    ]
    .into_iter()
    .enumerate()
    {
        let rect = Rect::new(x + i as i32 * 64, y, 22, BUTTON);
        let id = WidgetId("business.approval.wait", i as u32);
        if pass.button(id, rect, sign, false, "") && to != wait {
            let approval = Approval {
                wait_days: to,
                ..now
            };
            actions.push(Action::Issue(Command::SetApproval { approval }));
        }
    }
    let text = strings.with("ui.business.approval.days", &wait.to_string());
    pass.text(x + 26, y + 4, &text, theme::TEXT);
    y += BUTTON + 2;
    if now.mode == ApprovalMode::Rules {
        let mut x = put(pass, y, "ui.business.approval.takes");
        for (i, kind) in [
            ProductKind::Dedicated,
            ProductKind::Vps,
            ProductKind::Service,
            ProductKind::Colo,
        ]
        .into_iter()
        .enumerate()
        {
            let text = words::product(strings, kind);
            let rect = Rect::new(x, y, 92, BUTTON);
            x += 94;
            let id = WidgetId("business.approval.kind", i as u32);
            let tip = strings.get("ui.business.approval.takes.help");
            if pass.button(id, rect, &text, now.takes(kind), &tip) {
                let approval = Approval {
                    kinds: now.kinds ^ (1 << (kind as u8)),
                    ..now
                };
                actions.push(Action::Issue(Command::SetApproval { approval }));
            }
        }
        y += BUTTON + 2;
        let x = put(pass, y, "ui.business.approval.hold");
        let step = Money::from_units(25);
        let from = now.hold_from;
        let down = Money::from_cents((from.cents() - step.cents()).max(0));
        let up = from.plus(step);
        for (i, (sign, to)) in [("-", down), ("+", up)].into_iter().enumerate() {
            let rect = Rect::new(x + i as i32 * 100, y, 22, BUTTON);
            let id = WidgetId("business.approval.hold", i as u32);
            if pass.button(id, rect, sign, false, "") && to != from {
                let approval = Approval {
                    hold_from: to,
                    ..now
                };
                actions.push(Action::Issue(Command::SetApproval { approval }));
            }
        }
        let text = if from.cents() == 0 {
            strings.get("ui.business.approval.no_limit")
        } else {
            money(from)
        };
        pass.text(x + 26, y + 4, &text, theme::TEXT);
        y += BUTTON + 2;
    }
    Rect::new(area.x, y + 2, area.w, area.h - (y + 2 - area.y))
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
        let area = auto_suspend_row(pass, strings, world, area, actions);
        let area = approval_rows(pass, strings, world, area, actions);
        let state = &mut self.business;
        let mut clients: Vec<&Client> = business.clients().collect();
        // Those waiting on the player come first, then those behind with
        // payment, then by state and the newest.
        clients.sort_by_key(|c| {
            let waiting = c.state == ClientState::Requested;
            let behind = c.arrears.is_some();
            (!waiting, !behind, c.state, std::cmp::Reverse(c.number))
        });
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
        let column_of_clients = Rect::new(area.x, area.y, LIST, area.h);
        let cards: Vec<finder::Card> = clients
            .iter()
            .map(|client| {
                let (text, wants_a_look) = standing(world, strings, client);
                let kind = world.registry.segment.get(&client.segment);
                let kind = kind.map_or_else(String::new, |s| s.name.clone());
                let product = client.terms.product;
                let state = if client.state == ClientState::Requested {
                    (0, "ui.find.state.asking")
                } else if wants_a_look {
                    (1, "ui.find.state.attention")
                } else {
                    (2, "ui.find.state.fine")
                };
                finder::Card {
                    name: client.name.clone(),
                    words: format!("{} {text}", client.terms.name),
                    tags: vec![
                        vec![(0, kind)],
                        vec![(product as i64, words::product(strings, product))],
                        vec![(state.0, strings.get(state.1))],
                    ],
                    keys: vec![client.price_today().cents(), client.satisfaction.into()],
                }
            })
            .collect();
        let bar = finder::Bar {
            filters: &finder::names(strings, &["client_kind", "product", "state"]),
            sorts: &[
                finder::sort(strings, "listed", finder::By::Given),
                finder::sort(strings, "name", finder::By::Name),
                finder::sort(strings, "pays_most", finder::By::High(0)),
                finder::sort(strings, "unhappiest", finder::By::Low(1)),
            ],
        };
        let found = finder::find(
            pass,
            strings,
            &mut self.finds,
            "clients",
            "business.clients.find",
            column_of_clients,
            &bar,
            &cards,
        );
        let (shown, list) = (found.shown, found.rest);
        if found.changed {
            pass.scroll_to_top(CLIENTS);
            let numbers = shown.iter().map(|&i| Some(clients[i].number));
            let kept = finder::keep(state.client, numbers);
            if kept != state.client {
                state.client = kept;
                state.ending = None;
                pass.scroll_to_top(ABOUT);
            }
        }
        let chosen = state.client;
        let selected = shown
            .iter()
            .position(|&i| Some(clients[i].number) == chosen);
        let clicked = pass.list(
            CLIENTS,
            list,
            TALL_ROW,
            shown.len(),
            selected.or(Some(usize::MAX)),
            |pass, at, row, _| {
                let client = clients[shown[at]];
                let picked = selected == Some(at);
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
        if shown.is_empty() {
            finder::nothing(pass, strings, list);
        }
        if let Some(i) = clicked.map(|i| shown[i]) {
            state.client = Some(clients[i].number);
            state.ending = None;
            pass.scroll_to_top(ABOUT);
        }
        let Some(client) = state.client.and_then(|n| business.client(n)) else {
            return;
        };
        let x = column_of_clients.right() + 4;
        let side = Rect::new(x, area.y, area.right() - x, area.h);
        let apart = client.kept_apart()
            && client.state != ClientState::Requested
            && world.game.level_of(Skill::Network) != Complexity::Technician;
        let level = world.game.level_of(Skill::Network);
        let serving = matches!(client.state, ClientState::Setup | ClientState::Active);
        let secure = serving && level != Complexity::Technician;
        let attacked = secure
            && world
                .game
                .business()
                .attack()
                .is_some_and(|a| a.client == client.number);
        let rows_of_buttons = 2 + usize::from(apart) + usize::from(secure) + usize::from(attacked);
        let buttons = rows_of_buttons as i32 * (BUTTON + 2);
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
        if apart {
            let third = Rect::new(side.x, second.bottom() + 2, side.w, BUTTON);
            let plant = world.game.plant();
            let now = client.vlan.unwrap_or(SHARED_VLAN);
            let all: Vec<u16> = plant
                .vlan_numbers()
                .into_iter()
                .filter(|&n| plant.vlan_purpose(n) != Some(VlanPurpose::Management))
                .collect();
            let at = all.iter().position(|&n| n == now).unwrap_or(0);
            let next = all[(at + 1) % all.len()];
            let command = Command::SetClientVlan {
                client: number,
                vlan: Some(next),
            };
            let name = crate::hud::rack::vlans::label(strings, plant, now);
            let text = strings.with("ui.vlan.client", &name);
            let tip = strings.get("ui.vlan.client_tip");
            let ok = refusal(world, &command).is_none();
            if action_button(pass, WidgetId("business.vlan", 0), third, &text, ok, &tip) {
                actions.push(Action::Issue(command));
            }
        }
        let mut below = if apart {
            Rect::new(side.x, second.bottom() + 2 + BUTTON + 2, side.w, BUTTON)
        } else {
            Rect::new(side.x, second.bottom() + 2, side.w, BUTTON)
        };
        if secure {
            let on = world.game.business().is_filtered(number);
            let command = Command::SetFiltered {
                client: number,
                on: !on,
            };
            let fee = money(Money::from_cents(FILTER_FEE_CENTS_A_DAY));
            let key = if on {
                "ui.security.filter_off"
            } else {
                "ui.security.filter_on"
            };
            let text = strings.with(key, &fee);
            let tip = strings.get("ui.security.filter_tip");
            let ok = refusal(world, &command).is_none();
            if action_button(pass, WidgetId("business.filter", 0), below, &text, ok, &tip) {
                actions.push(Action::Issue(command));
            }
            below = Rect::new(side.x, below.bottom() + 2, side.w, BUTTON);
        }
        if attacked {
            let on = world.game.business().attack().is_some_and(|a| a.null_route);
            let command = Command::SetNullRoute {
                client: number,
                on: !on,
            };
            let key = if on {
                "ui.security.null_off"
            } else {
                "ui.security.null_on"
            };
            let tip = strings.get("ui.security.null_tip");
            let ok = refusal(world, &command).is_none();
            let text = strings.get(key);
            if action_button(pass, WidgetId("business.null", 0), below, &text, ok, &tip) {
                actions.push(Action::Issue(command));
            }
        }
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
        if client.arrears.is_some() {
            let suspend = client.state != ClientState::Suspended;
            let (label, help) = if suspend {
                ("ui.business.suspend", "ui.business.suspend_help")
            } else {
                ("ui.business.resume", "ui.business.resume_help")
            };
            let command = Command::SuspendClient {
                client: number,
                suspend,
            };
            let ok = refusal(world, &command).is_none();
            let id = WidgetId("business.suspend", 0);
            let tip = strings.get(help);
            if action_button(pass, id, first, &strings.get(label), ok, &tip) {
                actions.push(Action::Issue(command));
            }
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
