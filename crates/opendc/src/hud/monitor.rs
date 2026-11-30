//! The monitor: how the company and the site are doing, on one screen.

use opendc_sim::business::{ClientState, HOURS_SHOWN, HourSummary, LEVEL_POINTS};
use opendc_sim::plant::Kind;
use opendc_sim::{DaySummary, Money};
use opendc_ui::{Font, Pass, Rect, WidgetId, theme};

use super::cooling::hundredths;
use super::trouble::{self, Level};
use super::words::fill;
use super::{Hud, Screen, World, text_area, wrapped};
use crate::catalog::{bandwidth, money};
use crate::gear::label;
use crate::strings::Strings;

const TILE: i32 = 30;
/// How wide each of the two columns of charts is.
const CHARTS: i32 = 204;
const SIDE: WidgetId = WidgetId("monitor.side", 0);
/// Satisfaction at which clients are content, out of this.
const SATISFIED: u32 = 1000;

/// A length of time in its two largest units.
fn lasting(strings: &Strings, seconds: u64) -> String {
    let (days, hours) = (seconds / 86_400, seconds / 3600 % 24);
    let (minutes, seconds) = (seconds / 60 % 60, seconds % 60);
    let parts = [
        (days, "ui.monitor.days"),
        (hours, "ui.monitor.hours"),
        (minutes, "ui.monitor.minutes"),
        (seconds, "ui.monitor.seconds"),
    ];
    let first = parts.iter().position(|(n, _)| *n > 0).unwrap_or(3);
    parts[first..]
        .iter()
        .take(2)
        .map(|(n, key)| strings.with(key, &n.to_string()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The share of the time owed to clients that they were served, in parts of a
/// million. It only says all of it if they never went without.
fn served_ppm((owed, down): (u64, u64)) -> Option<u64> {
    (owed > 0).then(|| owed.saturating_sub(down) * 1_000_000 / owed)
}

/// Client uptime in large figures, and how long a day, a month and a year at
/// that figure would be without service.
fn uptime_panel(pass: &mut Pass<'_>, strings: &Strings, rect: Rect, record: (u64, u64)) {
    let title = strings.get("ui.monitor.uptime");
    pass.text(rect.x + 2, rect.y, &title, theme::HEADING);
    let well = Rect::new(rect.x, rect.y + Font::LINE, rect.w, rect.h - Font::LINE);
    pass.bevel(well, theme::WELL, false);
    let Some(ppm) = served_ppm(record) else {
        let text = strings.get("ui.monitor.no_uptime");
        let lines = pass.font().wrap(&text, well.w - 8);
        for (i, line) in lines.iter().enumerate() {
            let y = well.y + 6 + Font::LINE * i as i32;
            pass.text(well.x + 4, y, line, theme::TEXT_SOFT);
        }
        return;
    };
    let figure = format!("{}.{:03}%", ppm / 10_000, ppm % 10_000 / 10);
    let scale = 3;
    let width = pass.font().width(&figure) * scale;
    let color = if ppm >= 999_000 {
        theme::MONEY
    } else if ppm >= 990_000 {
        theme::TEXT
    } else {
        theme::WARNING
    };
    pass.text_scaled(
        well.x + (well.w - width) / 2,
        well.y + 5,
        &figure,
        color,
        scale,
    );
    let mut y = well.y + 8 + Font::HEIGHT * scale;
    let down = 1_000_000 - ppm;
    if down == 0 {
        let text = strings.get("ui.monitor.no_downtime");
        let x = well.x + (well.w - pass.font().width(&text)) / 2;
        pass.text(x, y + Font::LINE, &text, theme::TEXT);
        return;
    }
    for (key, days) in [("per_day", 1), ("per_month", 30), ("per_year", 365)] {
        let seconds = days * 86_400 * down / 1_000_000;
        let text = strings.with(&format!("ui.monitor.{key}"), &lasting(strings, seconds));
        let x = well.x + (well.w - pass.font().width(&text)) / 2;
        pass.text(x, y, &text, theme::TEXT);
        y += Font::LINE;
    }
}

/// How far above 1.00 the top of the PUE chart is at least, in hundredths.
const PUE_CHART: i64 = 100;

/// A PUE as it is charted: what is over 1.00, since no site does better.
fn over_one(pue: Option<u32>) -> i64 {
    pue.map_or(0, |p| i64::from(p.saturating_sub(100)))
}

/// For each hour shown, what the day ending with it netted. Bills are settled
/// once a day, so single hours say little.
fn day_by_hour(hours: &[HourSummary]) -> Vec<i64> {
    let first = hours.len().saturating_sub(HOURS_SHOWN);
    (first..hours.len())
        .map(|end| {
            let day = &hours[end.saturating_sub(23)..=end];
            day.iter()
                .fold(Money::ZERO, |sum, h| sum.plus(h.net))
                .cents()
        })
        .collect()
}

/// A chart of one figure an hour, the newest at the right. The top of the chart
/// is `full`, or the highest figure if that is more.
fn chart(pass: &mut Pass<'_>, rect: Rect, title: &str, latest: &str, values: &[i64], full: i64) {
    pass.text(rect.x + 2, rect.y, title, theme::HEADING);
    let width = pass.font().width(latest);
    pass.text(rect.right() - width - 2, rect.y, latest, theme::TEXT);
    let well = Rect::new(rect.x, rect.y + Font::LINE, rect.w, rect.h - Font::LINE);
    pass.bevel(well, theme::WELL, false);
    let inner = well.inset(2);
    let high = values.iter().copied().max().unwrap_or(0).max(full);
    let low = values.iter().copied().min().unwrap_or(0).min(0);
    let span = i128::from(high) - i128::from(low);
    if span == 0 {
        return;
    }
    let height = |v: i64| {
        let above = i128::from(v) - i128::from(low);
        (above * i128::from(inner.h - 1) / span) as i32
    };
    let zero = inner.bottom() - 1 - height(0);
    // The hours share the width between them, the newest at the right.
    let at = |hour: usize| inner.x + inner.w * hour as i32 / HOURS_SHOWN as i32;
    let first = HOURS_SHOWN.saturating_sub(values.len());
    for (i, &value) in values.iter().enumerate() {
        let y = inner.bottom() - 1 - height(value);
        let (top, bottom, color) = if value < 0 {
            (zero, y, theme::WARNING)
        } else {
            (y, zero, theme::MONEY)
        };
        let (left, right) = (at(first + i), at(first + i + 1));
        let bar = Rect::new(left, top, (right - left - 1).max(1), bottom - top + 1);
        pass.fill(bar, color);
    }
    pass.fill(Rect::new(inner.x, zero, inner.w, 1), theme::DARK);
}

impl Hud {
    pub(super) fn monitor_window(&mut self, pass: &mut Pass<'_>, world: &World<'_>) {
        let strings = &self.strings;
        let title = strings.get("ui.window.monitor");
        let area = pass.window(Screen::Monitor.id(), &title, theme::TITLE_BLUE);
        let game = world.game;
        let business = game.business();
        let history: Vec<&DaySummary> = game.history().collect();

        // The figures that matter most, side by side.
        let recent = &history[history.len().saturating_sub(30)..];
        let net = recent
            .iter()
            .fold(Money::ZERO, |sum, day| sum.plus(day.ledger.net()));
        let active: Vec<_> = business
            .clients()
            .filter(|c| c.state == ClientState::Active)
            .collect();
        let happiness = (!active.is_empty()).then(|| {
            let sum: u32 = active.iter().map(|c| u32::from(c.satisfaction)).sum();
            sum / active.len() as u32 * 100 / SATISFIED
        });
        let tiles = [
            ("cash", money(game.company().cash), game.company().cash),
            ("net", money(net), net),
            (
                "sales",
                money(business.monthly_sales().plus(business.contract_sales())),
                Money::ZERO,
            ),
            ("clients", active.len().to_string(), Money::ZERO),
            (
                "satisfaction",
                happiness.map_or_else(|| "-".to_owned(), |h| format!("{h}%")),
                Money::ZERO,
            ),
            (
                "reputation",
                fill(
                    &self.strings,
                    "ui.monitor.level",
                    &[
                        &business.level().to_string(),
                        &business.level_progress().to_string(),
                        &LEVEL_POINTS.to_string(),
                    ],
                ),
                Money::ZERO,
            ),
        ];
        let w = area.w / tiles.len() as i32;
        for (i, (key, value, sign)) in tiles.into_iter().enumerate() {
            let rect = Rect::new(area.x + w * i as i32, area.y, w - 2, TILE);
            pass.bevel(rect, theme::WELL, false);
            let name = strings.get(&format!("ui.monitor.{key}"));
            pass.text(rect.x + 4, rect.y + 4, &name, theme::TEXT_SOFT);
            let color = if sign < Money::ZERO {
                theme::WARNING
            } else {
                theme::TEXT
            };
            pass.text(rect.x + 4, rect.y + 6 + Font::LINE, &value, color);
        }

        // The charts, hour by hour.
        let top = area.y + TILE + 5;
        let each = (area.bottom() - top) / 3;
        let rect = |i: i32| Rect::new(area.x, top + each * i, CHARTS, each - 3);
        let hours: Vec<HourSummary> = business.hours().copied().collect();
        let shown = &hours[hours.len().saturating_sub(HOURS_SHOWN)..];
        let cash: Vec<i64> = shown.iter().map(|h| h.cash.cents()).collect();
        let daily = day_by_hour(&hours);
        let pue: Vec<i64> = shown.iter().map(|h| over_one(h.pue)).collect();
        let last_money = |v: &[i64]| {
            v.last()
                .map_or_else(|| "-".to_owned(), |&c| money(Money::from_cents(c)))
        };
        let pue_latest = shown
            .last()
            .and_then(|h| h.pue)
            .map_or_else(|| "-".to_owned(), hundredths);
        for (i, key, latest, values, full) in [
            (0, "chart_cash", last_money(&cash), &cash, 0),
            (1, "chart_net", last_money(&daily), &daily, 0),
            (2, "chart_pue", pue_latest, &pue, PUE_CHART),
        ] {
            let title = strings.get(&format!("ui.monitor.{key}"));
            chart(pass, rect(i), &title, &latest, values, full);
        }

        // The utilities, as shares of what they can carry.
        let beside = |i: i32| Rect::new(area.x + CHARTS + 4, top + each * i, CHARTS, each - 3);
        let power_share: Vec<i64> = shown.iter().map(|h| h.power_percent.into()).collect();
        let net_share: Vec<i64> = shown.iter().map(|h| h.internet_percent.into()).collect();
        let latest = |text: Option<String>| text.unwrap_or_else(|| "-".to_owned());
        let power_latest = latest(
            shown
                .last()
                .map(|h| format!("{} W, {}%", h.watts, h.power_percent)),
        );
        let net_latest = latest(shown.last().map(|h| {
            let mbps = u32::try_from(h.internet_kbps.div_ceil(1000)).unwrap_or(u32::MAX);
            format!("{}, {}%", bandwidth(mbps.into()), h.internet_percent)
        }));
        for (i, key, latest, values) in [
            (0, "chart_power", power_latest, &power_share),
            (1, "chart_internet", net_latest, &net_share),
        ] {
            let title = strings.get(&format!("ui.monitor.{key}"));
            chart(pass, beside(i), &title, &latest, values, 100);
        }
        uptime_panel(pass, strings, beside(2), game.service_record());

        if hours.is_empty() {
            let text = strings.get("ui.monitor.no_history");
            pass.text(area.x + 8, top + Font::LINE + 8, &text, theme::TEXT_SOFT);
        }

        // The side: what wants attention, then the site.
        let side = Rect::new(
            area.x + CHARTS * 2 + 10,
            top,
            area.w - CHARTS * 2 - 10,
            area.bottom() - top,
        );
        let mut rows = Vec::new();
        let plant = game.plant();
        let power = game.power_flow(world.registry);
        let network = game.network(world.registry);
        let company = strings.get("ui.problems.company");
        let alerts: Vec<String> = trouble::find(world, strings)
            .into_iter()
            .filter(|p| p.level != Level::Money || p.gear.is_none())
            .map(|p| {
                if p.subject == company {
                    p.text
                } else {
                    format!("{}: {}", p.subject, p.text)
                }
            })
            .collect();
        let internet = business.traffic().internet;

        let heading = strings.get("ui.monitor.attention");
        wrapped(pass, side, &heading, theme::HEADING, &mut rows);
        if alerts.is_empty() {
            let text = strings.get("ui.monitor.all_well");
            wrapped(pass, side, &text, theme::MONEY, &mut rows);
        }
        for alert in alerts {
            wrapped(pass, side, &alert, theme::WARNING, &mut rows);
        }

        rows.push((String::new(), theme::TEXT));
        let heading = strings.get("ui.monitor.site");
        wrapped(pass, side, &heading, theme::HEADING, &mut rows);
        if !power.panels.is_empty() {
            let text = fill(
                strings,
                "ui.monitor.power",
                &[
                    &power.panel_watts().to_string(),
                    &power.panel_percent().to_string(),
                ],
            );
            wrapped(pass, side, &text, theme::TEXT, &mut rows);
        }
        if internet.capacity_mbps > 0 {
            let text = fill(
                strings,
                "ui.business.internet",
                &[
                    &bandwidth(internet.capacity_mbps.into()),
                    &internet.percent().to_string(),
                    &internet.peak_percent().to_string(),
                ],
            );
            wrapped(pass, side, &text, theme::TEXT, &mut rows);
        }

        rows.push((String::new(), theme::TEXT));
        let heading = strings.get("ui.monitor.servers");
        wrapped(pass, side, &heading, theme::HEADING, &mut rows);
        let mut none = true;
        for (id, gear) in plant.gear() {
            if !gear.installed || !matches!(gear.kind, Kind::Server { .. }) {
                continue;
            }
            none = false;
            let watts = power.devices.get(&id).map_or(0, |d| d.watts);
            let (state, color) = match business.member(id) {
                _ if !power.running(id) => (strings.get("ui.monitor.off"), theme::TEXT_SOFT),
                None => (strings.get("ui.business.free_server"), theme::TEXT_SOFT),
                Some(_) if !network.online.contains_key(&id) => {
                    (strings.get("ui.monitor.offline"), theme::WARNING)
                }
                Some(member) => {
                    let clients = business.hosted(id).count().to_string();
                    let pool = business.pool(member.pool).map_or("?", |p| p.name.as_str());
                    let load = business.traffic().hosts.get(&id);
                    let text = fill(
                        strings,
                        "ui.monitor.in_service",
                        &[
                            pool,
                            &clients,
                            &load.map_or(0, |l| l.cpu).to_string(),
                            &load.map_or(0, |l| l.memory).to_string(),
                        ],
                    );
                    let color = if load.is_some_and(|l| l.overloaded()) {
                        theme::WARNING
                    } else {
                        theme::TEXT
                    };
                    (text, color)
                }
            };
            let line = format!("{}, {watts} W: {state}", label(strings, gear));
            wrapped(pass, side, &line, color, &mut rows);
        }
        if none {
            let text = strings.get("ui.monitor.no_servers");
            wrapped(pass, side, &text, theme::TEXT_SOFT, &mut rows);
        }
        text_area(pass, SIDE, side, &rows);
    }
}
