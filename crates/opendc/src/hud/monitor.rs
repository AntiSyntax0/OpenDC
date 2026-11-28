//! The monitor: how the company and the site are doing, on one screen.

use opendc_sim::business::{ClientState, DEBT_DAYS, MAX_REPUTATION};
use opendc_sim::plant::Kind;
use opendc_sim::{DaySummary, Money};
use opendc_ui::{Font, Pass, Rect, WidgetId, theme};

use super::business::contracts::standing;
use super::business::offline_reason;
use super::words::fill;
use super::{Hud, Screen, World, text_area, wrapped};
use crate::catalog::{bandwidth, money};
use crate::gear::{label, label_of};

const TILE: i32 = 30;
const CHARTS: i32 = 290;
const SIDE: WidgetId = WidgetId("monitor.side", 0);
/// The days a chart reaches back.
const DAYS: usize = 90;
/// A circuit this full is worth a warning.
const BUSY_PERCENT: u64 = 80;
/// Satisfaction at which clients are content, out of this.
const SATISFIED: u32 = 1000;

/// A chart of one figure a day, the newest at the right.
fn chart(pass: &mut Pass<'_>, rect: Rect, title: &str, latest: &str, values: &[i64]) {
    pass.text(rect.x + 2, rect.y, title, theme::HEADING);
    let width = pass.font().width(latest);
    pass.text(rect.right() - width - 2, rect.y, latest, theme::TEXT);
    let well = Rect::new(rect.x, rect.y + Font::LINE, rect.w, rect.h - Font::LINE);
    pass.bevel(well, theme::WELL, false);
    let inner = well.inset(2);
    let high = values.iter().copied().max().unwrap_or(0).max(0);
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
    let step = (inner.w / DAYS as i32).max(1);
    let first = inner.right() - step * values.len() as i32;
    for (i, &value) in values.iter().enumerate() {
        let y = inner.bottom() - 1 - height(value);
        let (top, bottom, color) = if value < 0 {
            (zero, y, theme::WARNING)
        } else {
            (y, zero, theme::MONEY)
        };
        let bar = Rect::new(
            first + step * i as i32,
            top,
            (step - 1).max(1),
            bottom - top + 1,
        );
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
                format!("{} / {MAX_REPUTATION}", business.reputation()),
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

        // The charts.
        let top = area.y + TILE + 5;
        let each = (area.bottom() - top) / 3;
        let rect = |i: i32| Rect::new(area.x, top + each * i, CHARTS, each - 3);
        let cash: Vec<i64> = history.iter().map(|d| d.closing_cash.cents()).collect();
        let daily: Vec<i64> = history.iter().map(|d| d.ledger.net().cents()).collect();
        let clients: Vec<i64> = history.iter().map(|d| d.clients.into()).collect();
        let last_money = |v: &[i64]| {
            v.last()
                .map_or_else(|| "-".to_owned(), |&c| money(Money::from_cents(c)))
        };
        let days = history.len().to_string();
        for (i, key, latest, values) in [
            (0, "chart_cash", last_money(&cash), &cash),
            (1, "chart_net", last_money(&daily), &daily),
            (
                2,
                "chart_clients",
                clients
                    .last()
                    .map_or_else(|| "-".to_owned(), ToString::to_string),
                &clients,
            ),
        ] {
            let title = strings.with(&format!("ui.monitor.{key}"), &days);
            chart(pass, rect(i), &title, &latest, values);
        }
        if history.is_empty() {
            let text = strings.get("ui.monitor.no_history");
            pass.text(area.x + 8, top + Font::LINE + 8, &text, theme::TEXT_SOFT);
        }

        // The side: what wants attention, then the site.
        let side = Rect::new(
            area.x + CHARTS + 6,
            top,
            area.w - CHARTS - 6,
            area.bottom() - top,
        );
        let mut rows = Vec::new();
        let plant = game.plant();
        let power = game.power_flow(world.registry);
        let network = game.network(world.registry);
        let mut alerts = Vec::new();
        if game.campus().suspended() {
            alerts.push(strings.get("ui.status.cut_off"));
        } else if business.days_in_debt() > 0 {
            let left = DEBT_DAYS.1.saturating_sub(business.days_in_debt());
            alerts.push(strings.with("ui.business.in_debt", &left.to_string()));
        }
        for (id, gear) in plant.gear() {
            if gear.main.tripped {
                alerts.push(strings.with("ui.monitor.tripped", &label_of(strings, game, id)));
            }
        }
        for (_, link) in plant.links() {
            if link.trip.tripped {
                let pdu = [link.a, link.b].into_iter().find_map(|end| match end {
                    opendc_sim::plant::End::Input { pdu } => Some(pdu),
                    _ => None,
                });
                if let Some(pdu) = pdu {
                    let name = label_of(strings, game, pdu);
                    alerts.push(strings.with("ui.monitor.tripped", &name));
                }
            }
        }
        for (&pdu, circuit) in &power.circuits {
            let percent = u64::from(circuit.peak_ma()) * 100 / u64::from(circuit.rating_ma.max(1));
            if circuit.live && percent >= BUSY_PERCENT {
                alerts.push(fill(
                    strings,
                    "ui.monitor.circuit_busy",
                    &[&label_of(strings, game, pdu), &percent.to_string()],
                ));
            }
        }
        for (id, member) in business.members() {
            let name = label_of(strings, game, id);
            if business.faults_on(id).any(|(_, f)| !f.swapped) {
                alerts.push(strings.with("ui.monitor.dead_drive", &name));
            }
            if member.install_left == 0 && !network.online.contains_key(&id) {
                let why = offline_reason(strings, world, &power, id);
                alerts.push(format!("{name}: {why}"));
            } else if business
                .traffic()
                .hosts
                .get(&id)
                .is_some_and(|load| load.overloaded())
            {
                alerts.push(strings.with("ui.monitor.overloaded", &name));
            }
        }
        let internet = business.traffic().internet;
        if internet.capacity_mbps > 0 && internet.peak_percent() > 100 {
            alerts.push(strings.get("ui.monitor.internet_full"));
        }
        let asking = business
            .clients()
            .filter(|c| c.state == ClientState::Requested)
            .count();
        if asking > 0 {
            alerts.push(strings.with("ui.monitor.asking", &asking.to_string()));
        }
        let behind = business
            .clients()
            .filter(|c| c.state == ClientState::Active && c.arrears.is_some())
            .count();
        if behind > 0 {
            alerts.push(strings.with("ui.monitor.behind", &behind.to_string()));
        }
        for contract in business.contracts() {
            let (text, warn) = standing(world, strings, contract);
            if warn {
                alerts.push(format!("{}: {text}", contract.job.client));
            }
        }
        let late = business.tickets().iter().filter(|t| t.late).count();
        if late > 0 {
            alerts.push(strings.with("ui.monitor.late_tickets", &late.to_string()));
        }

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
        if let Some(panel) = power.panel {
            let peak = panel.phase_ma.into_iter().max().unwrap_or(0);
            let percent = u64::from(peak) * 100 / u64::from(panel.rating_ma.max(1));
            let text = fill(
                strings,
                "ui.monitor.power",
                &[&panel.watts.to_string(), &percent.to_string()],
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
