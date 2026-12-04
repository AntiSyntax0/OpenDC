//! The company window: every site on one page, and what the company does
//! between them: insurance and safeguards, lines, and moving staff and spares.

use opendc_data::Id;
use opendc_render::Rgba;
use opendc_sim::disaster::{key as hazard_key, rate, risk};
use opendc_sim::geo;
use opendc_sim::plant::Stock;
use opendc_sim::{Command, Money, TICKS_PER_DAY};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::business::overview::news_line;
use super::{Action, Hud, Screen, World};
use crate::catalog::money;
use crate::locale::money_in;

const SITES: WidgetId = WidgetId("company.sites", 0);
const BODY: WidgetId = WidgetId("company.body", 0);
const LEFT: i32 = 300;
const CARD: i32 = 46;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Feed,
    Insurance,
    Safeguards,
    Links,
    Transfers,
}

const TABS: [(Tab, &str); 5] = [
    (Tab::Feed, "feed"),
    (Tab::Insurance, "insurance"),
    (Tab::Safeguards, "safeguards"),
    (Tab::Links, "links"),
    (Tab::Transfers, "transfers"),
];

#[derive(Debug, Default)]
pub struct CompanyState {
    tab: Tab,
    /// Where staff and spares are to be sent.
    destination: Option<u32>,
}

impl CompanyState {
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

fn permille(value: u32) -> String {
    format!("{}.{}%", value / 10, value % 10)
}

impl Hud {
    pub(super) fn company_window(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        actions: &mut Vec<Action>,
    ) {
        let title = self.strings.get("ui.window.company");
        let area = pass.window(Screen::Company.id(), &title, theme::TITLE_BROWN);
        let registry = world.registry;
        let game = world.real;
        let sites = game.sites();
        let summaries: Vec<_> = sites
            .list()
            .iter()
            .filter_map(|s| game.site_summary(registry, s.id))
            .collect();

        // Totals over every site.
        let income = summaries.iter().fold(Money::ZERO, |m, s| m.plus(s.income));
        let costs = summaries.iter().fold(Money::ZERO, |m, s| m.plus(s.costs));
        let clients: u32 = summaries.iter().map(|s| s.clients).sum();
        let staff: u32 = summaries.iter().map(|s| s.staff).sum();
        let strings = &self.strings;
        let total = strings
            .get("ui.company.total")
            .replacen("{}", &summaries.len().to_string(), 1)
            .replacen("{}", &clients.to_string(), 1)
            .replacen("{}", &staff.to_string(), 1);
        pass.text(area.x + 2, area.y + 2, &total, theme::HEADING);
        let month = strings
            .get("ui.company.month")
            .replacen("{}", &money(income), 1)
            .replacen("{}", &money(costs), 1)
            .replacen("{}", &money(income.minus(costs)), 1);
        let month = pass.font().fit(&month, LEFT - 4);
        pass.text(area.x + 2, area.y + 13, &month, theme::MONEY);

        // One card for each site.
        let list = Rect::new(area.x, area.y + 26, LEFT, area.h - 26);
        let active = sites.active();
        let picked = pass.list(
            SITES,
            list,
            CARD,
            summaries.len(),
            None,
            |pass, i, row, over| {
                let s = &summaries[i];
                let is_active = s.id == active;
                let face = if is_active {
                    theme::SELECTED
                } else if over {
                    theme::FACE_HOVER
                } else {
                    theme::FACE
                };
                pass.bevel(row, face, true);
                let (main, soft) = if is_active {
                    (theme::TEXT_LIGHT, theme::TEXT_LIGHT)
                } else {
                    (theme::TEXT, theme::TEXT_SOFT)
                };
                let name = site_label(strings, game, registry, s.id);
                let state = if !s.serving {
                    (strings.get("ui.company.down"), theme::WARNING)
                } else if is_active {
                    (strings.get("ui.company.on_view"), theme::TEXT_LIGHT)
                } else {
                    (String::new(), soft)
                };
                let right = pass.font().width(&state.0);
                let name = pass.font().fit(&name, row.w - right - 12);
                pass.text(row.x + 4, row.y + 3, &name, main);
                pass.text(row.right() - right - 4, row.y + 3, &state.0, state.1);
                let place = s.place.as_ref().map(|p| Self::place_name(registry, p));
                let place = place.unwrap_or_else(|| strings.get("ui.company.unplaced"));
                let net = s.income.minus(s.costs);
                let mut where_ = place;
                if let Some(entry) = s.place.as_ref().and_then(|p| registry.place.get(p))
                    && let Some(local) = money_in(registry, &entry.spec.country, net)
                {
                    where_ = format!("{where_}  {local}");
                }
                let where_ = pass.font().fit(&where_, row.w - 8);
                pass.text(row.x + 4, row.y + 13, &where_, soft);
                let books = strings
                    .get("ui.company.books")
                    .replacen("{}", &money(s.income), 1)
                    .replacen("{}", &money(s.costs), 1)
                    .replacen("{}", &money(net), 1);
                let books = pass.font().fit(&books, row.w - 8);
                pass.text(
                    row.x + 4,
                    row.y + 23,
                    &books,
                    if net.cents() < 0 && !is_active {
                        theme::WARNING
                    } else {
                        main
                    },
                );
                let pue = s
                    .pue_hundredths
                    .map_or("-".to_owned(), |p| format!("{}.{:02}", p / 100, p % 100));
                let uptime = s.uptime_permille.map_or("-".to_owned(), permille);
                let mut figures = strings
                    .get("ui.company.figures")
                    .replacen(
                        "{}",
                        &format!("{}.{}", s.it_watts / 1000, s.it_watts % 1000 / 100),
                        1,
                    )
                    .replacen("{}", &pue, 1)
                    .replacen("{}", &uptime, 1)
                    .replacen("{}", &s.clients.to_string(), 1)
                    .replacen("{}", &s.staff.to_string(), 1);
                if s.coming > 0 {
                    figures = format!("{figures}  !{}", s.coming);
                }
                let figures = pass.font().fit(&figures, row.w - 8);
                let color = if s.coming > 0 && !is_active {
                    theme::WARNING
                } else {
                    soft
                };
                pass.text(row.x + 4, row.y + 33, &figures, color);
            },
        );
        if let Some(i) = picked {
            let site = summaries[i].id;
            if site != active {
                actions.push(Action::Issue(Command::SwitchSite { site }));
            }
        }

        let body = Rect::new(list.right() + 6, area.y, area.w - LEFT - 6, area.h);
        let mut x = body.x;
        let width = body.w / TABS.len() as i32;
        for (i, (tab, key)) in TABS.into_iter().enumerate() {
            let rect = Rect::new(x, body.y, width - 2, 16);
            let label = self.strings.get(&format!("ui.company.tab.{key}"));
            if pass.button(
                WidgetId("company.tab", i as u32),
                rect,
                &label,
                self.company.tab == tab,
                "",
            ) {
                self.company.tab = tab;
            }
            x += width;
        }
        let pane = Rect::new(body.x, body.y + 20, body.w, body.h - 20);
        match self.company.tab {
            Tab::Feed => self.company_feed(pass, world, pane),
            Tab::Insurance => self.company_insurance(pass, world, pane, actions),
            Tab::Safeguards => self.company_safeguards(pass, world, pane, actions),
            Tab::Links => self.company_links(pass, world, pane, actions),
            Tab::Transfers => self.company_transfers(pass, world, pane, actions),
        }
    }

    /// The news of every site, newest first, and what is coming.
    fn company_feed(&self, pass: &mut Pass<'_>, world: &World<'_>, pane: Rect) {
        let game = world.real;
        let strings = &self.strings;
        let mut lines: Vec<(opendc_data::Date, String, Rgba)> = Vec::new();
        for site in game.sites().list() {
            let Some(business) = game.site_business(site.id) else {
                continue;
            };
            let name = site_label(strings, game, world.registry, site.id);
            for news in business.news() {
                let (text, color) = news_line(strings, news);
                lines.push((news.date, format!("{name}: {text}"), color));
            }
        }
        lines.sort_by_key(|a| std::cmp::Reverse(a.0));
        if lines.is_empty() {
            pass.text(
                pane.x + 2,
                pane.y + 2,
                &strings.get("ui.company.no_news"),
                theme::TEXT_SOFT,
            );
            return;
        }
        pass.list(BODY, pane, 22, lines.len(), None, |pass, i, row, _| {
            let (_, text, color) = &lines[i];
            for (n, part) in pass.font().wrap(text, row.w - 6).iter().take(2).enumerate() {
                pass.text(row.x + 3, row.y + 2 + n as i32 * 10, part, *color);
            }
        });
    }

    fn company_insurance(
        &self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        pane: Rect,
        actions: &mut Vec<Action>,
    ) {
        let (registry, game) = (world.registry, world.real);
        let strings = &self.strings;
        let mut y = pane.y + 2;
        let hazards = game
            .plant()
            .place()
            .and_then(|p| registry.place.get(p))
            .map(|e| &e.spec.hazards);
        let Some(hazards) = hazards else {
            for line in pass
                .font()
                .wrap(&strings.get("ui.company.no_place"), pane.w - 4)
            {
                pass.text(pane.x + 2, y, &line, theme::TEXT_SOFT);
                y += 10;
            }
            return;
        };
        let score = risk(hazards);
        let intro = strings.with("ui.company.risk", &score.to_string());
        pass.text(pane.x + 2, y, &intro, theme::TEXT);
        y += 12;
        let now = game.disasters().policy().cloned();
        let none = Rect::new(pane.x, y, pane.w, 16);
        let label = strings.get("ui.company.no_insurance");
        if pass.button(
            WidgetId("company.policy", 0),
            none,
            &label,
            now.is_none(),
            "",
        ) && now.is_some()
        {
            actions.push(Action::Issue(Command::SetInsurance { policy: None }));
        }
        y += 18;
        for (i, (id, entry)) in registry.policy.iter().enumerate() {
            let premium = Money::from_units(entry.spec.monthly_per_risk * i64::from(score));
            let label = strings
                .get("ui.company.policy")
                .replacen("{}", &entry.name, 1)
                .replacen("{}", &entry.spec.cover_percent.to_string(), 1)
                .replacen("{}", &money(premium), 1);
            let on = now.as_ref() == Some(id);
            let rect = Rect::new(pane.x, y, pane.w, 16);
            if pass.button(
                WidgetId("company.policy", i as u32 + 1),
                rect,
                &label,
                on,
                &entry.description,
            ) && !on
            {
                actions.push(Action::Issue(Command::SetInsurance {
                    policy: Some(id.clone()),
                }));
            }
            y += 18;
        }
        let fees = strings.with("ui.company.fees", &money(game.disaster_fees(registry)));
        pass.text(pane.x + 2, y + 2, &fees, theme::MONEY);
        y += 14;
        // What is forecast, and what has happened.
        let now_tick = game.tick();
        for d in game.disasters().coming() {
            let name = strings.get(&format!("ui.hazard.{}", hazard_key(d.hazard)));
            let days = d.from.saturating_sub(now_tick) / u64::from(TICKS_PER_DAY);
            let text = if d.begun {
                strings.with("ui.company.under_way", &name)
            } else {
                strings
                    .get("ui.company.forecast")
                    .replacen("{}", &name, 1)
                    .replacen("{}", &days.to_string(), 1)
            };
            if y + 10 < pane.bottom() {
                pass.text(pane.x + 2, y, &text, theme::WARNING);
                y += 10;
            }
        }
        for p in game.disasters().past().iter().rev().take(4) {
            let name = strings.get(&format!("ui.hazard.{}", hazard_key(p.hazard)));
            let text = strings
                .get("ui.company.past")
                .replacen("{}", &name, 1)
                .replacen("{}", &money(p.bill), 1)
                .replacen("{}", &money(p.insured), 1);
            if y + 10 < pane.bottom() {
                let text = pass.font().fit(&text, pane.w - 4);
                pass.text(pane.x + 2, y, &text, theme::TEXT_SOFT);
                y += 10;
            }
        }
    }

    fn company_safeguards(
        &self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        pane: Rect,
        actions: &mut Vec<Action>,
    ) {
        let (registry, game) = (world.registry, world.real);
        let strings = &self.strings;
        let hazards = game
            .plant()
            .place()
            .and_then(|p| registry.place.get(p))
            .map(|e| e.spec.hazards.clone());
        let Some(hazards) = hazards else {
            pass.text(
                pane.x + 2,
                pane.y + 2,
                &strings.get("ui.company.no_place"),
                theme::TEXT_SOFT,
            );
            return;
        };
        // The ones that matter here first.
        let mut all: Vec<_> = registry.safeguard.iter().collect();
        all.sort_by_key(|(id, e)| {
            (
                std::cmp::Reverse(rate(&hazards, e.spec.protects)),
                (*id).clone(),
            )
        });
        let built = game.disasters().safeguards();
        let clicked = pass.list(BODY, pane, 30, all.len(), None, |pass, i, row, over| {
            let (id, entry) = all[i];
            let have = built.contains(id);
            let face = if have {
                theme::SELECTED
            } else if over {
                theme::FACE_HOVER
            } else {
                theme::FACE
            };
            pass.bevel(row, face, true);
            let (main, soft) = if have {
                (theme::TEXT_LIGHT, theme::TEXT_LIGHT)
            } else {
                (theme::TEXT, theme::TEXT_SOFT)
            };
            let name = pass.font().fit(&entry.name, row.w - 8);
            pass.text(row.x + 4, row.y + 3, &name, main);
            let at_risk = rate(&hazards, entry.spec.protects);
            let hazard = strings.get(&format!("ui.hazard.{}", hazard_key(entry.spec.protects)));
            let facts = if have {
                strings.with(
                    "ui.company.built",
                    &money(Money::from_units(entry.spec.monthly)),
                )
            } else {
                strings
                    .get("ui.company.guard")
                    .replacen("{}", &money(Money::from_units(entry.spec.price)), 1)
                    .replacen("{}", &money(Money::from_units(entry.spec.monthly)), 1)
            };
            let line = format!(
                "{hazard} -{}%  {facts}  ({at_risk})",
                entry.spec.cut_percent
            );
            let line = pass.font().fit(&line, row.w - 8);
            pass.text(row.x + 4, row.y + 15, &line, soft);
        });
        if let Some(i) = clicked {
            let (id, _) = all[i];
            let safeguard = id.clone();
            actions.push(Action::Issue(if built.contains(id) {
                Command::RemoveSafeguard { safeguard }
            } else {
                Command::BuildSafeguard { safeguard }
            }));
        }
    }

    fn company_links(
        &self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        pane: Rect,
        actions: &mut Vec<Action>,
    ) {
        let (registry, game) = (world.registry, world.real);
        let strings = &self.strings;
        let sites = game.sites();
        let here = sites.active();
        let others: Vec<u32> = sites
            .list()
            .iter()
            .map(|s| s.id)
            .filter(|&s| s != here)
            .collect();
        let mut y = pane.y + 2;
        for line in pass
            .font()
            .wrap(&strings.get("ui.company.links_help"), pane.w - 4)
        {
            pass.text(pane.x + 2, y, &line, theme::TEXT_SOFT);
            y += 10;
        }
        y += 4;
        if others.is_empty() {
            pass.text(
                pane.x + 2,
                y,
                &strings.get("ui.company.one_site"),
                theme::TEXT,
            );
            return;
        }
        let list = Rect::new(pane.x, y, pane.w, pane.bottom() - y);
        let clicked = pass.list(BODY, list, 30, others.len(), None, |pass, i, row, over| {
            let other = others[i];
            let (a, b) = (here.min(other), here.max(other));
            let linked = sites.links().iter().any(|l| l.a == a && l.b == b);
            let face = if linked {
                theme::SELECTED
            } else if over {
                theme::FACE_HOVER
            } else {
                theme::FACE
            };
            pass.bevel(row, face, true);
            let (main, soft) = if linked {
                (theme::TEXT_LIGHT, theme::TEXT_LIGHT)
            } else {
                (theme::TEXT, theme::TEXT_SOFT)
            };
            let name = site_label(strings, game, registry, other);
            pass.text(
                row.x + 4,
                row.y + 3,
                &pass.font().fit(&name, row.w - 8),
                main,
            );
            let km = match (game.site_place(here), game.site_place(other)) {
                (Some(p), Some(q)) => geo::between(registry, p, q),
                _ => None,
            };
            let mut line = String::new();
            if let Some(km) = km {
                line = strings
                    .get("ui.company.distance")
                    .replacen("{}", &km.to_string(), 1)
                    .replacen("{}", &geo::latency_ms(km).to_string(), 1);
                if km < geo::APART_KM {
                    line = format!("{line}  {}", strings.get("ui.company.too_near"));
                }
            }
            if let Ok((install, monthly)) = game.link_price(registry, here, other) {
                let price = if linked {
                    strings.with("ui.company.link_monthly", &money(monthly))
                } else {
                    strings
                        .get("ui.company.link_price")
                        .replacen("{}", &money(install), 1)
                        .replacen("{}", &money(monthly), 1)
                };
                line = format!("{line}  {price}");
            }
            pass.text(
                row.x + 4,
                row.y + 15,
                &pass.font().fit(&line, row.w - 8),
                soft,
            );
        });
        if let Some(i) = clicked {
            let other = others[i];
            let (a, b) = (here.min(other), here.max(other));
            let linked = sites.links().iter().any(|l| l.a == a && l.b == b);
            actions.push(Action::Issue(if linked {
                Command::UnlinkSites { a, b }
            } else {
                Command::LinkSites { a, b }
            }));
        }
    }

    fn company_transfers(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        pane: Rect,
        actions: &mut Vec<Action>,
    ) {
        let (registry, game) = (world.registry, world.real);
        let sites = game.sites();
        let here = sites.active();
        let others: Vec<u32> = sites
            .list()
            .iter()
            .map(|s| s.id)
            .filter(|&s| s != here)
            .collect();
        let strings = &self.strings;
        if others.is_empty() {
            pass.text(
                pane.x + 2,
                pane.y + 2,
                &strings.get("ui.company.one_site"),
                theme::TEXT,
            );
            return;
        }
        if !self
            .company
            .destination
            .is_some_and(|d| others.contains(&d))
        {
            self.company.destination = others.first().copied();
        }
        let to = self.company.destination.unwrap_or(others[0]);
        let mut x = pane.x;
        pass.text(
            x + 2,
            pane.y + 4,
            &strings.get("ui.company.send_to"),
            theme::TEXT,
        );
        x += pass.font().width(&strings.get("ui.company.send_to")) + 8;
        for (i, &other) in others.iter().enumerate() {
            let name = site_label(strings, game, registry, other);
            let w = (pass.font().width(&name) + 12)
                .min(pane.right() - x)
                .max(20);
            if x + w > pane.right() {
                break;
            }
            let rect = Rect::new(x, pane.y, w, 16);
            if pass.button(
                WidgetId("company.to", i as u32),
                rect,
                &name,
                other == to,
                "",
            ) {
                self.company.destination = Some(other);
            }
            x += w + 2;
        }
        let strings = &self.strings;
        let (move_cost, move_minutes) = game.move_price(registry, to).unwrap_or((Money::ZERO, 0));
        let (ship_cost, _) = game.ship_price(registry, to).unwrap_or((Money::ZERO, 0));
        let help = strings
            .get("ui.company.transfer_help")
            .replacen("{}", &money(move_cost), 1)
            .replacen("{}", &(move_minutes / 60).to_string(), 1)
            .replacen("{}", &money(ship_cost), 1);
        let mut y = pane.y + 20;
        for line in pass.font().wrap(&help, pane.w - 4) {
            pass.text(pane.x + 2, y, &line, theme::TEXT_SOFT);
            y += 10;
        }
        // Staff, and then spare parts, each as a row that sends on a click.
        enum Row {
            Staff(u32, String),
            Spare(Stock, String),
            Heading(String),
            Moving(String),
        }
        let mut rows: Vec<Row> = Vec::new();
        rows.push(Row::Heading(strings.get("ui.company.staff")));
        for e in game.business().staff() {
            let role = registry.staff.get(&e.role).map_or("?", |r| r.name.as_str());
            rows.push(Row::Staff(e.number, format!("{role} #{}", e.number)));
        }
        rows.push(Row::Heading(strings.get("ui.company.spares")));
        for (stock, count) in game.plant().spares() {
            let name = registry.name_of(&stock.part).unwrap_or("?");
            rows.push(Row::Spare(stock.clone(), format!("{name} x{count}")));
        }
        if !sites.transit().is_empty() {
            rows.push(Row::Heading(strings.get("ui.company.on_the_way")));
            for trip in sites.transit() {
                let what = match &trip.cargo {
                    opendc_sim::sites::Cargo::Staff(e) => registry
                        .staff
                        .get(&e.role)
                        .map_or("?", |r| r.name.as_str())
                        .to_owned(),
                    opendc_sim::sites::Cargo::Spares { stock, count } => {
                        format!("{} x{count}", registry.name_of(&stock.part).unwrap_or("?"))
                    }
                };
                let left = trip.arrives.saturating_sub(game.tick()) / 60;
                let line = strings
                    .get("ui.company.trip")
                    .replacen("{}", &what, 1)
                    .replacen("{}", &site_label(strings, game, registry, trip.to), 1)
                    .replacen("{}", &left.to_string(), 1);
                rows.push(Row::Moving(line));
            }
        }
        let list = Rect::new(pane.x, y + 2, pane.w, pane.bottom() - y - 2);
        let clicked = pass.list(BODY, list, 13, rows.len(), None, |pass, i, row, over| {
            if over && matches!(rows[i], Row::Staff(..) | Row::Spare(..)) {
                pass.fill(row, theme::ROW_HOVER);
            }
            let (text, color) = match &rows[i] {
                Row::Heading(t) => (t.clone(), theme::HEADING),
                Row::Staff(_, t) | Row::Spare(_, t) => (t.clone(), theme::TEXT),
                Row::Moving(t) => (t.clone(), theme::TEXT_SOFT),
            };
            pass.text(
                row.x + 3,
                row.y + 3,
                &pass.font().fit(&text, row.w - 6),
                color,
            );
        });
        if let Some(i) = clicked {
            match &rows[i] {
                Row::Staff(employee, _) => {
                    actions.push(Action::Issue(Command::TransferStaff {
                        employee: *employee,
                        to,
                    }));
                }
                Row::Spare(stock, _) => {
                    let part: Id = stock.part.clone();
                    actions.push(Action::Issue(Command::ShipSpares {
                        part,
                        length_m: stock.length_m,
                        count: 1,
                        to,
                    }));
                }
                _ => {}
            }
        }
    }
}

/// What a site is called, even if it has no name and is not on the map.
fn site_label(
    strings: &crate::strings::Strings,
    game: &opendc_sim::GameState,
    registry: &opendc_data::Registry,
    site: u32,
) -> String {
    let name = game.site_name(registry, site);
    if name.is_empty() {
        strings.get("ui.company.main_site")
    } else {
        name
    }
}
